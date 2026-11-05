//! Modo servidor (fase 5): firma con API key, dominios permitidos, auditoría
//! y administración de keys.
//!
//! Mismas reglas que la API REST de la versión 1.x (`api/routes/*.py`,
//! `db/api_keys.py`, `auth.py`), con dos correcciones:
//! - al crear una key se respetan `check_domains` y `expires_at` (la 1.x los
//!   ignoraba y la key quedaba sin restricciones);
//! - todo ocurre en memoria: no se leen rutas locales a pedido del cliente.

use std::sync::Arc;

use sha2::{Digest, Sha256};
use td_domain::ports::{Clock, Downloader, Pkcs12Opener, SecureRandom};
use td_domain::server::{
    Admin, AdminAuthenticator, AllowedDomain, ApiKey, ApiKeyRepository, ApiKeyUpdate, AuditAction,
    AuditEntry, AuditLog, Micros, NewApiKey, NewAuditEntry,
};
use td_domain::{DomainError, Result};
use td_x509::ParsedCert;
use tracing::{info, warn};

use crate::signatures::{self, SignatureListing};
use crate::{SignKind, SignOptions, SignedDocument, SigningUseCases, ValidatedSignature};
use crate::{Storage, ValidationUseCases};

pub const KEY_PREFIX: &str = "tda_";
pub const INVALID_KEY: &str = "API key inválida o inactiva";

/// SHA-256 hex de la key en claro: lo que se guarda (compatible con la 1.x).
///
/// Sin sal ni pepper a propósito: las keys son 256 bits aleatorios, así que el
/// hash no se puede invertir por fuerza bruta, y las keys ya emitidas por el
/// versión 1.x siguen funcionando.
pub fn hash_key(raw: &str) -> String {
    hex(&Sha256::digest(raw.as_bytes()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// `tda_` + 64 hex (32 bytes aleatorios), como `secrets.token_hex(32)`.
pub fn generate_key(random: &dyn SecureRandom) -> Result<String> {
    let mut buf = [0u8; 32];
    random.fill(&mut buf)?;
    Ok(format!("{KEY_PREFIX}{}", hex(&buf)))
}

/// `urllib.parse.urlparse(url).hostname`: host en minúsculas, sin puerto,
/// usuario ni corchetes de IPv6.
pub fn url_host(url: &str) -> Option<String> {
    let rest = match url.find("://") {
        Some(i)
            if url[..i]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) =>
        {
            &url[i + 3..]
        }
        _ => url.strip_prefix("//")?,
    };
    let netloc = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = netloc.rsplit_once('@').map_or(netloc, |(_, h)| h);
    let host = if let Some(v6) = host.strip_prefix('[') {
        v6.split(']').next().unwrap_or("")
    } else {
        host.split(':').next().unwrap_or("")
    };
    (!host.is_empty()).then(|| host.to_lowercase())
}

/// UUID en texto (`8-4-4-4-12` hex), como exige la columna `uuid`.
pub fn check_key_id(id: &str) -> Result<()> {
    let ok = id.len() == 36
        && id.char_indices().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        });
    if ok {
        Ok(())
    } else {
        Err(DomainError::invalid(format!(
            "id de API key inválido: {id:?}"
        )))
    }
}

/// Origen de un documento en el servidor.
#[derive(Debug, Clone)]
pub enum Document {
    Url(String),
    Content(Vec<u8>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CertificateStatus {
    NotYetValid,
    Valid,
    Expired,
}

impl CertificateStatus {
    /// Valor de `status` en la API REST.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotYetValid => "no_iniciado",
            Self::Valid => "vigente",
            Self::Expired => "vencido",
        }
    }
}

/// `certificate-details` de un `.pfx`: solo vigencia por fecha, sin cadena ni revocación.
#[derive(Debug, Clone)]
pub struct PfxDetails {
    pub subject: String,
    pub issuer: String,
    pub serial_number: String,
    pub not_before: i64,
    pub not_after: i64,
    pub is_ca: bool,
    pub status: CertificateStatus,
    /// Segundos desde la época.
    pub checked_at: i64,
}

#[derive(Clone)]
pub struct ServerUseCases {
    pub keys: Arc<dyn ApiKeyRepository>,
    pub audit: Arc<dyn AuditLog>,
    pub admins: Arc<dyn AdminAuthenticator>,
    /// Con [`Storage::Memory`].
    pub signing: SigningUseCases,
    pub validation: ValidationUseCases,
    pub downloader: Arc<dyn Downloader>,
    pub pkcs12: Arc<dyn Pkcs12Opener>,
    pub clock: Arc<dyn Clock>,
    /// Generador de las API keys.
    pub random: Arc<dyn SecureRandom>,
}

impl ServerUseCases {
    fn now_micros(&self) -> Micros {
        self.clock.now_unix() * 1_000_000
    }

    // -- API keys (clientes) ------------------------------------------------

    /// Valida la key en claro y registra su uso. Mismo error para "no existe",
    /// "revocada" y "vencida": no se revela cuál.
    pub async fn authenticate(&self, raw: &str) -> Result<ApiKey> {
        let key = self
            .keys
            .find_by_hash(&hash_key(raw))
            .await?
            .filter(|k| k.usable(self.now_micros()))
            .ok_or_else(|| DomainError::unauthenticated(INVALID_KEY))?;
        self.keys.touch(&key.id).await?;
        Ok(key)
    }

    /// Con `check_domains`, el PFX tiene que venir de un dominio permitido.
    pub async fn authorize_pfx(&self, key: &ApiKey, pfx_url: &str) -> Result<()> {
        if !key.check_domains {
            return Ok(());
        }
        let Some(domain) = url_host(pfx_url) else {
            return Err(DomainError::forbidden(
                "La key requiere validación de dominio pero pfx_url no tiene dominio válido",
            ));
        };
        if self.keys.is_domain_allowed(&key.id, &domain).await? {
            Ok(())
        } else {
            Err(DomainError::forbidden(format!(
                "Dominio '{domain}' no permitido para esta API key"
            )))
        }
    }

    /// Firma y deja constancia en la auditoría (también si falla).
    pub async fn sign(
        &self,
        key: &ApiKey,
        kind: SignKind,
        opts: &SignOptions,
    ) -> Result<SignedDocument> {
        debug_assert_eq!(self.signing.config.storage, Storage::Memory);
        self.authorize_pfx(key, &opts.pfx_url).await?;
        let result = self.signing.sign(kind, opts).await;
        let (action, pages) = match kind {
            SignKind::Document => (
                AuditAction::SignDocument,
                result.as_ref().map_or(0, |s| s.pages_stamped as i32),
            ),
            // La 1.x registra siempre 1 para el membrete.
            SignKind::Membrete => (AuditAction::SignMembreteDocument, 1),
        };
        let entry = NewAuditEntry {
            api_key_id: Some(key.id.clone()),
            action,
            pfx_domain: url_host(&opts.pfx_url),
            pdf_hash: result.as_ref().ok().map(|s| hex(&Sha256::digest(&s.bytes))),
            pages_stamped: pages,
            success: result.is_ok(),
            error: result.as_ref().err().map(ToString::to_string),
        };
        if let Err(e) = self.audit.record(entry).await {
            warn!("Error en audit log: {e}");
        }
        result
    }

    async fn load(&self, doc: &Document) -> Result<Vec<u8>> {
        match doc {
            Document::Content(b) => Ok(b.clone()),
            Document::Url(url) => {
                info!("Descargando archivo desde: {url}");
                self.downloader.download(url).await
            }
        }
    }

    pub async fn list_signatures(&self, doc: &Document) -> Result<Vec<SignatureListing>> {
        signatures::list(&self.load(doc).await?)
    }

    pub async fn validate(&self, doc: &Document) -> Result<Vec<ValidatedSignature>> {
        self.validation.validate_bytes(&self.load(doc).await?).await
    }

    /// Detalle del certificado de un `.pfx` remoto (sin firmar nada).
    pub async fn pfx_details(&self, key: &ApiKey, url: &str, password: &str) -> Result<PfxDetails> {
        self.authorize_pfx(key, url).await?;
        if url.is_empty() {
            return Err(DomainError::invalid("pfx_url es requerido"));
        }
        let scheme = url
            .split_once(':')
            .map(|(s, _)| s.to_ascii_lowercase())
            .unwrap_or_default();
        if scheme != "http" && scheme != "https" {
            return Err(DomainError::invalid(format!(
                "Esquema de URL no permitido para PFX: '{scheme}'"
            )));
        }
        info!("Descargando PFX desde: {url}");
        let bytes = self.downloader.download(url).await?;
        // Como la 1.x: un PFX ilegible es un error del recurso (500), no de parámetros.
        let signer = self
            .pkcs12
            .open(&bytes, password)
            .map_err(|e| DomainError::internal(e.to_string()))?;
        let cert = ParsedCert::from_der(&signer.certificate_chain()[0].0)?;
        let now = self.clock.now_unix();
        let status = if now < cert.not_before() {
            CertificateStatus::NotYetValid
        } else if now > cert.not_after() {
            CertificateStatus::Expired
        } else {
            CertificateStatus::Valid
        };
        Ok(PfxDetails {
            subject: cert.subject_rfc4514(),
            issuer: cert.issuer_rfc4514(),
            serial_number: cert.serial_decimal(),
            not_before: cert.not_before(),
            not_after: cert.not_after(),
            is_ca: cert.is_ca(),
            status,
            checked_at: now,
        })
    }

    // -- Administración ------------------------------------------------------

    /// Verifica el token del administrador (JWT de Zitadel).
    pub async fn admin(&self, token: &str) -> Result<Admin> {
        self.admins.authenticate(token).await
    }

    /// Devuelve la key en claro (se muestra una sola vez) y su registro.
    pub async fn create_key(
        &self,
        name: &str,
        check_domains: bool,
        expires_at: Option<Micros>,
    ) -> Result<(String, ApiKey)> {
        let raw = generate_key(self.random.as_ref())?;
        let key = self
            .keys
            .insert(NewApiKey {
                name: name.to_string(),
                key_hash: hash_key(&raw),
                check_domains,
                expires_at,
            })
            .await?;
        info!("API key creada: {name:?}");
        Ok((raw, key))
    }

    pub async fn list_keys(&self) -> Result<Vec<ApiKey>> {
        self.keys.list().await
    }

    async fn key_or_404(&self, id: &str) -> Result<ApiKey> {
        check_key_id(id)?;
        self.keys
            .get(id)
            .await?
            .ok_or_else(|| DomainError::not_found("Key no encontrada"))
    }

    pub async fn get_key(&self, id: &str) -> Result<(ApiKey, Vec<AllowedDomain>)> {
        let key = self.key_or_404(id).await?;
        let domains = self.keys.domains(id).await?;
        Ok((key, domains))
    }

    pub async fn update_key(&self, id: &str, update: &ApiKeyUpdate) -> Result<ApiKey> {
        let key = self.key_or_404(id).await?;
        if !key.is_active {
            return Err(DomainError::conflict(
                "No se puede modificar una key revocada",
            ));
        }
        if update.is_empty() {
            return Err(DomainError::invalid("No hay campos para actualizar"));
        }
        self.keys.update(id, update).await?;
        info!("API key actualizada: {id} — {update:?}");
        self.key_or_404(id).await
    }

    pub async fn revoke_key(&self, id: &str) -> Result<()> {
        check_key_id(id)?;
        if !self.keys.revoke(id).await? {
            return Err(DomainError::not_found("Key no encontrada o ya revocada"));
        }
        info!("API key revocada: {id}");
        Ok(())
    }

    pub async fn add_domain(&self, id: &str, domain: &str) -> Result<String> {
        let key = self.key_or_404(id).await?;
        if !key.is_active {
            return Err(DomainError::conflict(
                "No se pueden agregar dominios a una key revocada",
            ));
        }
        if !key.check_domains {
            return Err(DomainError::conflict(
                "La key no tiene check_domains habilitado; actívalo antes de agregar dominios",
            ));
        }
        // Se compara con el host de la URL, que siempre va en minúsculas.
        let domain = domain.trim().to_lowercase();
        if domain.is_empty() {
            return Err(DomainError::invalid("domain es requerido"));
        }
        if !self.keys.add_domain(id, &domain).await? {
            return Err(DomainError::conflict("Dominio ya registrado para esta key"));
        }
        Ok(domain)
    }

    pub async fn remove_domain(&self, id: &str, domain: &str) -> Result<()> {
        check_key_id(id)?;
        self.keys.remove_domain(id, &domain.to_lowercase()).await
    }

    pub async fn audit_entries(&self, limit: i64, offset: i64) -> Result<Vec<AuditEntry>> {
        if limit < 0 || offset < 0 {
            return Err(DomainError::invalid(
                "limit y offset no pueden ser negativos",
            ));
        }
        self.audit.list(limit, offset).await
    }
}

/// Repositorios en memoria (pruebas y desarrollo sin PostgreSQL).
pub mod memory {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    use td_domain::Result;
    use td_domain::ports::BoxFuture;
    use td_domain::server::*;

    fn now() -> Micros {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_micros() as i64)
    }

    /// UUID con forma de v4 a partir de un contador: estos repositorios son
    /// dobles de prueba, no necesitan aleatoriedad (y así son deterministas).
    fn uuid_v4() -> String {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let mut b = [0u8; 16];
        b[8..].copy_from_slice(&NEXT.fetch_add(1, Ordering::Relaxed).to_be_bytes());
        b[6] = (b[6] & 0x0f) | 0x40;
        b[8] = (b[8] & 0x3f) | 0x80;
        let h = super::hex(&b);
        format!(
            "{}-{}-{}-{}-{}",
            &h[0..8],
            &h[8..12],
            &h[12..16],
            &h[16..20],
            &h[20..32]
        )
    }

    struct Row {
        key: ApiKey,
        hash: String,
    }

    #[derive(Default)]
    pub struct MemoryKeys {
        rows: Mutex<Vec<Row>>,
        /// (key, dominio, alta); key `None` = global.
        domains: Mutex<Vec<(Option<String>, String, Micros)>>,
    }

    impl MemoryKeys {
        /// Dominio permitido para todas las keys (`api_key_id IS NULL`).
        pub fn allow_global(&self, domain: &str) {
            self.domains
                .lock()
                .unwrap()
                .push((None, domain.to_string(), now()));
        }
    }

    fn ready<'a, T: Send + 'a>(v: T) -> BoxFuture<'a, T> {
        Box::pin(std::future::ready(v))
    }

    impl ApiKeyRepository for MemoryKeys {
        fn insert(&self, new: NewApiKey) -> BoxFuture<'_, Result<ApiKey>> {
            let key = ApiKey {
                id: uuid_v4(),
                name: new.name,
                is_active: true,
                check_domains: new.check_domains,
                created_at: now(),
                last_used_at: None,
                expires_at: new.expires_at,
            };
            self.rows.lock().unwrap().push(Row {
                key: key.clone(),
                hash: new.key_hash,
            });
            ready(Ok(key))
        }
        fn find_by_hash<'a>(&'a self, h: &'a str) -> BoxFuture<'a, Result<Option<ApiKey>>> {
            let rows = self.rows.lock().unwrap();
            ready(Ok(rows.iter().find(|r| r.hash == h).map(|r| r.key.clone())))
        }
        fn touch<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<()>> {
            for r in self.rows.lock().unwrap().iter_mut() {
                if r.key.id == id {
                    r.key.last_used_at = Some(now());
                }
            }
            ready(Ok(()))
        }
        fn get<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Option<ApiKey>>> {
            let rows = self.rows.lock().unwrap();
            ready(Ok(rows
                .iter()
                .find(|r| r.key.id == id)
                .map(|r| r.key.clone())))
        }
        fn list(&self) -> BoxFuture<'_, Result<Vec<ApiKey>>> {
            let rows = self.rows.lock().unwrap();
            ready(Ok(rows.iter().rev().map(|r| r.key.clone()).collect()))
        }
        fn update<'a>(&'a self, id: &'a str, u: &'a ApiKeyUpdate) -> BoxFuture<'a, Result<()>> {
            for r in self.rows.lock().unwrap().iter_mut() {
                if r.key.id == id {
                    if let Some(n) = &u.name {
                        r.key.name = n.clone();
                    }
                    if let Some(c) = u.check_domains {
                        r.key.check_domains = c;
                    }
                    if let Some(e) = u.expires_at {
                        r.key.expires_at = e;
                    }
                }
            }
            ready(Ok(()))
        }
        fn revoke<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<bool>> {
            let mut rows = self.rows.lock().unwrap();
            let hit = rows
                .iter_mut()
                .find(|r| r.key.id == id && r.key.is_active)
                .map(|r| r.key.is_active = false)
                .is_some();
            ready(Ok(hit))
        }
        fn domains<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Vec<AllowedDomain>>> {
            let d = self.domains.lock().unwrap();
            ready(Ok(d
                .iter()
                .filter(|(k, _, _)| k.as_deref() == Some(id))
                .map(|(_, domain, at)| AllowedDomain {
                    domain: domain.clone(),
                    created_at: *at,
                })
                .collect()))
        }
        fn add_domain<'a>(&'a self, id: &'a str, domain: &'a str) -> BoxFuture<'a, Result<bool>> {
            let mut d = self.domains.lock().unwrap();
            let dup = d
                .iter()
                .any(|(k, x, _)| k.as_deref() == Some(id) && x == domain);
            if !dup {
                d.push((Some(id.to_string()), domain.to_string(), now()));
            }
            ready(Ok(!dup))
        }
        fn remove_domain<'a>(&'a self, id: &'a str, domain: &'a str) -> BoxFuture<'a, Result<()>> {
            self.domains
                .lock()
                .unwrap()
                .retain(|(k, x, _)| !(k.as_deref() == Some(id) && x == domain));
            ready(Ok(()))
        }
        fn is_domain_allowed<'a>(
            &'a self,
            id: &'a str,
            domain: &'a str,
        ) -> BoxFuture<'a, Result<bool>> {
            let d = self.domains.lock().unwrap();
            ready(Ok(d.iter().any(|(k, x, _)| {
                (k.is_none() || k.as_deref() == Some(id)) && x == domain
            })))
        }
    }

    #[derive(Default)]
    pub struct MemoryAudit {
        entries: Mutex<Vec<NewAuditEntry>>,
        /// Para resolver `key_name` como el `LEFT JOIN` de PostgreSQL.
        pub keys: Option<std::sync::Arc<MemoryKeys>>,
    }

    impl MemoryAudit {
        pub fn new(keys: std::sync::Arc<MemoryKeys>) -> Self {
            Self {
                entries: Mutex::default(),
                keys: Some(keys),
            }
        }
    }

    impl AuditLog for MemoryAudit {
        fn record(&self, entry: NewAuditEntry) -> BoxFuture<'_, Result<()>> {
            self.entries.lock().unwrap().push(entry);
            ready(Ok(()))
        }
        fn list(&self, limit: i64, offset: i64) -> BoxFuture<'_, Result<Vec<AuditEntry>>> {
            let entries = self.entries.lock().unwrap();
            let name = |id: &Option<String>| {
                let keys = self.keys.as_ref()?;
                let rows = keys.rows.lock().unwrap();
                rows.iter()
                    .find(|r| Some(&r.key.id) == id.as_ref())
                    .map(|r| r.key.name.clone())
            };
            let out = entries
                .iter()
                .enumerate()
                .rev()
                .skip(offset as usize)
                .take(limit as usize)
                .map(|(i, e)| AuditEntry {
                    id: i as i64 + 1,
                    api_key_id: e.api_key_id.clone(),
                    key_name: name(&e.api_key_id),
                    action: e.action.as_str().into(),
                    pfx_domain: e.pfx_domain.clone(),
                    pdf_hash: e.pdf_hash.clone(),
                    pages_stamped: Some(e.pages_stamped),
                    success: e.success,
                    error: e.error.clone(),
                    time: now(),
                })
                .collect();
            ready(Ok(out))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bytes 0, 1, 2…: distintos en cada llamada.
    struct Counter(std::sync::atomic::AtomicU8);

    impl SecureRandom for Counter {
        fn fill(&self, buf: &mut [u8]) -> Result<()> {
            for b in buf {
                *b = self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            Ok(())
        }
    }

    #[test]
    fn key_format_and_hash() {
        let random = Counter(Default::default());
        let k = generate_key(&random).unwrap();
        assert!(k.starts_with("tda_") && k.len() == 68);
        assert_eq!(&k[4..10], "000102");
        assert_ne!(generate_key(&random).unwrap(), k);
        // hashlib.sha256(b"abc").hexdigest()
        assert_eq!(
            hash_key("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn host_like_urlparse() {
        let cases = [
            ("http://127.0.0.1:8000/fir.pfx", Some("127.0.0.1")),
            ("https://User:pw@Files.Gob.PE/a?b#c", Some("files.gob.pe")),
            ("https://[::1]:443/x", Some("::1")),
            ("file:///etc/passwd", None),
            ("", None),
            ("sin-esquema", None),
            ("//host.test/x", Some("host.test")),
        ];
        for (url, want) in cases {
            assert_eq!(url_host(url).as_deref(), want, "{url}");
        }
    }

    #[test]
    fn key_ids() {
        assert!(check_key_id("1a1e690e-490d-4d33-8471-dab3789fb8bb").is_ok());
        assert!(check_key_id("abc").is_err());
        assert!(check_key_id("1a1e690e-490d-4d33-8471-dab3789fb8bg").is_err());
    }
}
