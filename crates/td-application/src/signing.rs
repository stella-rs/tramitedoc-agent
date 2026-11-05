//! Firma de documentos (fase 3): `sign_document` y `sign_membrete_document`.
//!
//! Mismo flujo que la versión 1.x (`handlers/signing*.py`, `pdf_signer.py`):
//! una revisión PAdES por cada página firmada, todas con la misma caja,
//! calculada sobre el documento original.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use td_domain::ports::{
    Clock, Downloader, FileStore, MachineInfoProvider, Pkcs12Opener, Signer, TimestamperFactory,
};
use td_domain::{DomainError, Result};
use td_pades::{PdfDocument, SignatureSpec, SigningTime, sign_pdf};
use td_stamp::{StampData, render};
use td_x509::ParsedCert;
use td_x509::models::KEYCHAIN_PREFIX;
use tracing::info;

use crate::CertificateUseCases;
use crate::desktop::TEMP_DIR;

/// Perú no tiene horario de verano: UTC-5 fijo (como la versión 1.x).
const PERU_OFFSET_MINUTES: i32 = -300;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignKind {
    /// `sign_document`: estándar, V°B° o numerador según las opciones.
    Document,
    /// `sign_membrete_document`: banda de membrete en la página 1.
    Membrete,
}

#[derive(Debug, Clone)]
pub enum SignerSource {
    /// Certificado del equipo (DNIe, Keychain, almacén MY).
    Certificate { id: String, pin: String },
    /// `.pfx` remoto.
    Pkcs12Url { url: String, password: String },
}

#[derive(Debug, Clone, Default)]
pub struct SignOptions {
    pub url: String,
    /// Flujo de escritorio: el archivo ya está en disco y la salida queda al lado.
    pub local_path: String,
    pub filename: String,
    pub certificate_id: String,
    pub pin: String,
    pub pfx_url: String,
    pub pfx_password: String,
    pub cargo: String,
    pub ruc: String,
    pub motivo: String,
    pub lugar: String,
    pub logo_url: String,
    pub logo_path: String,
    pub stamp_x: f64,
    pub stamp_y: f64,
    pub visto_bueno: bool,
    pub vb_orden: u32,
    pub page_mode: String,
    pub pages: Vec<i64>,
    pub lugar_y_fecha: String,
    pub nombre_doc: String,
    pub membrete_solo: bool,
    pub tsa_url: String,
    pub client_name: String,
    pub client_version: String,
    /// Contenido del PDF (gRPC, servidor): tiene prioridad sobre `url` y `local_path`.
    pub content: Option<Vec<u8>>,
    /// Contenido del `.pfx`: tiene prioridad sobre `pfx_url`.
    pub pfx_content: Option<Vec<u8>>,
    /// PNG del logo: tiene prioridad sobre `logo_path` y `logo_url`.
    pub logo_content: Option<Vec<u8>>,
}

/// Dónde quedan los documentos.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Storage {
    /// Agente de escritorio: entrada y salida en `documents_path` (o junto a `local_path`).
    #[default]
    Disk,
    /// Servidor: todo en memoria; no se aceptan rutas locales (`local_path`, `logo_path`).
    Memory,
}

#[derive(Debug, Clone)]
pub struct SignedDocument {
    /// Vacío con [`Storage::Memory`].
    pub path: PathBuf,
    pub filename: String,
    pub bytes: Vec<u8>,
    pub pages_stamped: usize,
    /// Campos de firma creados (uno por página).
    pub field_names: Vec<String>,
    /// Se agregó sello de tiempo (PAdES-B-T).
    pub timestamped: bool,
    /// Se incrustó información de validación completa (PAdES-B-LT).
    pub ltv: bool,
}

#[derive(Debug, Clone)]
pub struct SigningConfig {
    pub documents_path: PathBuf,
    /// Carpeta de logos instalados (`logo.png`, `logo-vb.png`).
    pub assets_dir: PathBuf,
    pub agent_version: String,
    /// "Windows" | "macOS" | "Linux" (para la "Ubicación" de auditoría).
    pub os_name: String,
    pub contact_info: String,
    pub default_logo_url: String,
    pub default_tsa_url: String,
    pub storage: Storage,
}

#[derive(Clone)]
pub struct SigningUseCases {
    pub files: Arc<dyn FileStore>,
    pub downloader: Arc<dyn Downloader>,
    pub certificates: CertificateUseCases,
    pub pkcs12: Arc<dyn Pkcs12Opener>,
    pub timestampers: Arc<dyn TimestamperFactory>,
    pub machine: Arc<dyn MachineInfoProvider>,
    pub clock: Arc<dyn Clock>,
    pub config: SigningConfig,
    /// Para PAdES-B-LT: cadenas y revocación. `None` = no se agrega LTV.
    pub ltv: Option<crate::ValidationUseCases>,
}

/// `resolve_pages` (`stamper/pages.py`), páginas base 1.
pub fn resolve_pages(mode: &str, pages: &[i64], total: usize) -> Vec<usize> {
    let total_i = total as i64;
    match mode {
        "first" => vec![1],
        "last" => vec![total],
        "odd" => (1..=total).step_by(2).collect(),
        "even" => (2..=total).step_by(2).collect(),
        "list" => pages
            .iter()
            .filter(|p| (1..=total_i).contains(*p))
            .map(|p| *p as usize)
            .collect(),
        _ => (1..=total).collect(),
    }
}

/// `_next_sig_name`: primer `{prefix}N` libre.
fn next_name(prefix: &str, used: &[String]) -> String {
    (1..)
        .map(|n| format!("{prefix}{n}"))
        .find(|n| !used.contains(n))
        .expect("hay nombres libres")
}

impl SigningUseCases {
    pub async fn sign(&self, kind: SignKind, opts: &SignOptions) -> Result<SignedDocument> {
        if (opts.url.is_empty() && opts.local_path.is_empty() && opts.content.is_none())
            || opts.filename.is_empty()
        {
            return Err(DomainError::invalid(
                "url (o local_path) y filename son requeridos",
            ));
        }
        let memory = self.config.storage == Storage::Memory;
        if memory && opts.content.is_none() && !opts.local_path.is_empty() {
            return Err(DomainError::invalid(
                "local_path no está disponible en el servidor: usar url o el contenido",
            ));
        }
        if opts.certificate_id.is_empty() && opts.pfx_url.is_empty() && opts.pfx_content.is_none() {
            return Err(DomainError::invalid(
                "Se requiere certificate_id (DNIe/Windows) o pfx_url (PFX)",
            ));
        }
        if kind == SignKind::Membrete
            && (opts.lugar_y_fecha.is_empty() || opts.nombre_doc.is_empty())
        {
            return Err(DomainError::invalid(
                "lugar_y_fecha y nombre_doc son requeridos para firma con membrete",
            ));
        }
        info!(
            "sign_document: URL={} LocalPath={} Filename={}",
            opts.url, opts.local_path, opts.filename
        );

        let stem = Path::new(&opts.filename)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let ext = Path::new(&opts.filename)
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_else(|| ".pdf".into());
        let signed_filename = format!("{stem}[F]{ext}");

        let (original, signed_path) = if memory {
            let bytes = match &opts.content {
                Some(c) => c.clone(),
                None => {
                    info!("Descargando archivo desde: {}", opts.url);
                    self.downloader.download(&opts.url).await?
                }
            };
            (bytes, None)
        } else if opts.content.is_none() && !opts.local_path.is_empty() {
            let local = PathBuf::from(&opts.local_path);
            let dir = local.parent().map(Path::to_path_buf).unwrap_or_default();
            (
                self.files.read(&local).await?,
                Some(dir.join(&signed_filename)),
            )
        } else {
            let temp = self.config.documents_path.join(TEMP_DIR);
            self.files.create_dir_all(&temp).await?;
            let original = td_domain::paths::join_inside(&temp, &opts.filename)?;
            let bytes = match &opts.content {
                Some(c) => c.clone(),
                None => {
                    info!("Descargando archivo desde: {}", opts.url);
                    self.downloader.download(&opts.url).await?
                }
            };
            self.files.write(&original, &bytes).await?;
            info!("Descargados {} bytes → {}", bytes.len(), original.display());
            (bytes, Some(temp.join(&signed_filename)))
        };

        let (signer, provider) = self.signer(opts).await?;
        let leaf = ParsedCert::from_der(&signer.certificate_chain()[0].0)?;
        let cn = leaf.common_name();
        let logo = self.logo(opts).await;

        let pdf = PdfDocument::parse(&original)?;
        let time = SigningTime {
            unix: self.clock.now_unix(),
            utc_offset_minutes: PERU_OFFSET_MINUTES,
        };
        let data = StampData {
            nombre_completo: cn,
            cargo: opts.cargo.clone(),
            motivo: if opts.motivo.is_empty() {
                "Firma Digital".into()
            } else {
                opts.motivo.clone()
            },
            fecha: time,
            visto_bueno: kind == SignKind::Document && opts.visto_bueno,
            stamp_x: opts.stamp_x,
            stamp_y: opts.stamp_y,
            vb_orden: opts.vb_orden,
            lugar_y_fecha: opts.lugar_y_fecha.clone(),
            nombre_doc: opts.nombre_doc.clone(),
            membrete_solo: kind == SignKind::Document && opts.membrete_solo,
        };
        let logo = logo.and_then(|bytes| td_stamp::render::Logo::from_png(&bytes).ok());

        let (pages, bounds, appearance, prefix) = match kind {
            SignKind::Membrete => {
                let b = td_stamp::membrete(&pdf);
                let logo = match logo {
                    Some(l) => Some(l),
                    None => self.default_logo(false).await,
                };
                (
                    vec![1],
                    b,
                    render::render_membrete(&data, &b, logo.as_ref()),
                    "FirmaDigital",
                )
            }
            SignKind::Document => {
                let pages = resolve_pages(
                    if opts.page_mode.is_empty() {
                        "all"
                    } else {
                        &opts.page_mode
                    },
                    &opts.pages,
                    pdf.page_count(),
                );
                info!("Páginas a firmar: {pages:?}");
                let b = td_stamp::calculate(&pdf, &data);
                let logo = if data.membrete_solo {
                    None
                } else if logo.is_some() {
                    logo
                } else {
                    self.default_logo(data.visto_bueno).await
                };
                let prefix = if data.membrete_solo {
                    "NumeracionDigital"
                } else if data.visto_bueno {
                    "VistoDigital"
                } else {
                    "FirmaDigital"
                };
                (pages, b, render::render(&data, &b, logo.as_ref()), prefix)
            }
        };

        let mut used: Vec<String> = pdf.signature_fields().into_iter().map(|f| f.name).collect();
        let tsa_url = if opts.tsa_url.is_empty() {
            &self.config.default_tsa_url
        } else {
            &opts.tsa_url
        };
        let timestamper = if tsa_url.is_empty() {
            None
        } else {
            Some(self.timestampers.for_url(tsa_url)?)
        };
        let location = self.audit_location(opts, provider);
        let reason = data.motivo.clone();

        let mut current = original;
        let mut field_names = Vec::new();
        for page in &pages {
            let field_name = next_name(prefix, &used);
            used.push(field_name.clone());
            field_names.push(field_name.clone());
            let spec = SignatureSpec {
                field_name,
                page_index: page - 1,
                rect: bounds.rect(),
                appearance: appearance.clone(),
                reason: reason.clone(),
                location: location.clone(),
                contact_info: self.config.contact_info.clone(),
                time,
            };
            current = sign_pdf(&current, &spec, signer.as_ref(), timestamper.as_deref()).await?;
        }
        // PAdES-B-LT: solo con sello de tiempo y si la información quedó completa.
        let mut ltv = false;
        if timestamper.is_some()
            && let Some(validation) = &self.ltv
        {
            match td_pades::ltv::add_ltv(&current, &validation.context().await).await {
                Ok((with_dss, report)) if report.complete => {
                    info!(
                        "LTV: {} certificados, {} OCSP, {} CRL",
                        report.certs, report.ocsps, report.crls
                    );
                    current = with_dss;
                    ltv = true;
                }
                Ok((_, report)) => tracing::warn!(
                    "LTV incompleto; se entrega PAdES-B-T: {}",
                    report.problems.join("; ")
                ),
                Err(e) => tracing::warn!("No se pudo agregar LTV; se entrega PAdES-B-T: {e}"),
            }
        }
        let path = match signed_path {
            Some(p) => {
                self.files.write(&p, &current).await?;
                info!("Documento firmado exitosamente: {}", p.display());
                p
            }
            None => {
                info!("Documento firmado exitosamente: {signed_filename} (en memoria)");
                PathBuf::new()
            }
        };
        Ok(SignedDocument {
            path,
            filename: signed_filename,
            bytes: current,
            pages_stamped: pages.len(),
            field_names,
            timestamped: timestamper.is_some(),
            ltv,
        })
    }

    async fn signer(&self, opts: &SignOptions) -> Result<(Box<dyn Signer>, &'static str)> {
        if let Some(pfx) = &opts.pfx_content {
            return Ok((self.pkcs12.open(pfx, &opts.pfx_password)?, "PKCS12"));
        }
        if !opts.pfx_url.is_empty() {
            let scheme = opts
                .pfx_url
                .split_once(':')
                .map(|(s, _)| s.to_ascii_lowercase())
                .unwrap_or_default();
            if scheme != "http" && scheme != "https" {
                return Err(DomainError::invalid(format!(
                    "Esquema de URL no permitido para PFX: '{scheme}'"
                )));
            }
            info!("Descargando PFX desde: {}", opts.pfx_url);
            let bytes = self.downloader.download(&opts.pfx_url).await?;
            info!("PFX descargado: {} bytes", bytes.len());
            return Ok((self.pkcs12.open(&bytes, &opts.pfx_password)?, "PKCS12"));
        }
        let signer = self
            .certificates
            .signer(&opts.certificate_id, &opts.pin)
            .await?;
        let provider = if self.config.os_name == "Windows" {
            "MSCAPI"
        } else if opts.certificate_id.starts_with(KEYCHAIN_PREFIX) {
            "macOS Keychain"
        } else {
            "PC/SC"
        };
        Ok((signer, provider))
    }

    /// `logo_path` si existe; si no, `logo_url` (o el del config) descargado.
    async fn logo(&self, opts: &SignOptions) -> Option<Vec<u8>> {
        if let Some(logo) = &opts.logo_content {
            return Some(logo.clone());
        }
        // En el servidor no se leen archivos locales a pedido del cliente.
        if self.config.storage == Storage::Disk
            && !opts.logo_path.is_empty()
            && self.files.exists(Path::new(&opts.logo_path)).await
        {
            return self.files.read(Path::new(&opts.logo_path)).await.ok();
        }
        let url = if opts.logo_url.is_empty() {
            &self.config.default_logo_url
        } else {
            &opts.logo_url
        };
        if url.is_empty() {
            return None;
        }
        match self.downloader.download(url).await {
            Ok(bytes) => {
                info!("Logo descargado desde URL: {url}");
                Some(bytes)
            }
            Err(e) => {
                tracing::warn!("No se pudo descargar el logo ({e}); se firma sin logo");
                None
            }
        }
    }

    /// Logo instalado: `logo-vb.png` para V°B°, `logo.png` para el resto.
    async fn default_logo(&self, visto_bueno: bool) -> Option<td_stamp::render::Logo> {
        let file = if visto_bueno {
            "logo-vb.png"
        } else {
            "logo.png"
        };
        let bytes = self
            .files
            .read(&self.config.assets_dir.join(file))
            .await
            .ok()?;
        td_stamp::render::Logo::from_png(&bytes).ok()
    }

    /// "Ubicación" PAdES con trazabilidad técnica, formato FirmaONPE:
    /// `<Producto> <versión>, <proveedor>, <SO>, <usuario>, <ip>, <hostname> | <cliente>`.
    fn audit_location(&self, opts: &SignOptions, provider: &str) -> String {
        let m = self.machine.machine_info();
        let product = format!("Firma GRA {}", self.config.agent_version);
        let base = [
            product.as_str(),
            provider,
            &self.config.os_name,
            &m.username,
            &m.ip_address,
            &m.hostname,
        ]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
        let client_name = if opts.client_name.is_empty() {
            "SGD Web"
        } else {
            &opts.client_name
        };
        let client = if opts.client_version.is_empty() {
            client_name.to_string()
        } else {
            format!("{client_name} {}", opts.client_version)
                .trim()
                .to_string()
        };
        format!("{base} | {client}")
    }
}
