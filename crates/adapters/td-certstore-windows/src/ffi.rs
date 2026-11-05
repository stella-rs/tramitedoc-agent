//! Llamadas a CryptoAPI / CNG. Único lugar de este crate con `unsafe`.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::ptr::{null, null_mut};

use td_domain::model::DigestAlgorithm;
use td_domain::{DomainError, Result};
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::Security::Cryptography as wc;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{KEYEVENTF_KEYUP, VK_MENU, keybd_event};
use windows_sys::Win32::UI::WindowsAndMessaging as wm;
use windows_sys::core::BOOL;

const CRYPT_ACQUIRE_ONLY_NCRYPT_KEY_FLAG: u32 = 0x0004_0000;
const CRYPT_ACQUIRE_PREFER_NCRYPT_KEY_FLAG: u32 = 0x0001_0000;
const CRYPT_ACQUIRE_SILENT_FLAG: u32 = 0x0000_0040;
const CERT_NCRYPT_KEY_SPEC: u32 = 0xFFFF_FFFF;
const AT_KEYEXCHANGE: u32 = 1;
const AT_SIGNATURE: u32 = 2;
const NCRYPT_PAD_PKCS1_FLAG: u32 = 0x2;
const HP_HASHVAL: u32 = 2;
const PP_KEYEXCHANGE_PIN: u32 = 32;
const PP_SIGNATURE_PIN: u32 = 33;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Almacén "MY" del usuario. Se cierra al soltarse.
pub struct Store(wc::HCERTSTORE);

impl Store {
    pub fn open_my() -> Result<Self> {
        let name = wide("MY");
        // SAFETY: `name` termina en NUL y vive durante la llamada.
        let h = unsafe { wc::CertOpenSystemStoreW(0, name.as_ptr()) };
        if h.is_null() {
            return Err(DomainError::internal(
                "No se pudo abrir el almacén de certificados MY",
            ));
        }
        Ok(Self(h))
    }

    /// DER de todos los certificados del almacén.
    pub fn certificates(&self) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        let mut prev: *const wc::CERT_CONTEXT = null();
        loop {
            // SAFETY: `prev` es nulo o el contexto devuelto por la llamada anterior
            // (CertEnumCertificatesInStore lo libera).
            let ctx = unsafe { wc::CertEnumCertificatesInStore(self.0, prev) };
            if ctx.is_null() {
                break;
            }
            // SAFETY: contexto válido hasta la próxima enumeración.
            let c = unsafe { &*ctx };
            if !c.pbCertEncoded.is_null() && c.cbCertEncoded > 0 {
                // SAFETY: el buffer tiene `cbCertEncoded` bytes.
                out.push(
                    unsafe {
                        std::slice::from_raw_parts(c.pbCertEncoded, c.cbCertEncoded as usize)
                    }
                    .to_vec(),
                );
            }
            prev = ctx;
        }
        out
    }

    /// Contexto (duplicado) del primer certificado que cumple `pred`.
    pub fn find(&self, mut pred: impl FnMut(&[u8]) -> bool) -> Option<CertContext> {
        let mut prev: *const wc::CERT_CONTEXT = null();
        loop {
            // SAFETY: ver `certificates`.
            let ctx = unsafe { wc::CertEnumCertificatesInStore(self.0, prev) };
            if ctx.is_null() {
                return None;
            }
            // SAFETY: ver `certificates`.
            let c = unsafe { &*ctx };
            if !c.pbCertEncoded.is_null() && c.cbCertEncoded > 0 {
                // SAFETY: ver `certificates`.
                let der = unsafe {
                    std::slice::from_raw_parts(c.pbCertEncoded, c.cbCertEncoded as usize)
                };
                if pred(der) {
                    // SAFETY: se duplica para que sobreviva a la enumeración; se
                    // libera en `CertContext::drop`. Liberamos además el original.
                    let dup = unsafe { wc::CertDuplicateCertificateContext(ctx) };
                    unsafe { wc::CertFreeCertificateContext(ctx) };
                    return Some(CertContext(dup));
                }
            }
            prev = ctx;
        }
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        // SAFETY: handle abierto por CertOpenSystemStoreW.
        unsafe { wc::CertCloseStore(self.0, 0) };
    }
}

pub struct CertContext(*const wc::CERT_CONTEXT);

impl Drop for CertContext {
    fn drop(&mut self) {
        // SAFETY: contexto obtenido con CertDuplicateCertificateContext.
        unsafe { wc::CertFreeCertificateContext(self.0) };
    }
}

pub enum Engine {
    Cng,
    Capi,
}

/// Firma `digest` con la clave privada del certificado. Devuelve la firma
/// cruda (RSA PKCS#1 v1.5; ECDSA en `r || s`) y el motor usado.
pub fn sign(
    ctx: &CertContext,
    pin: &str,
    algorithm: DigestAlgorithm,
    digest: &[u8],
    is_ec: bool,
) -> Result<(Vec<u8>, Engine)> {
    let mut key: usize = 0;
    let mut spec: u32 = 0;
    let mut caller_free: BOOL = 0;
    let acquired = [
        CRYPT_ACQUIRE_ONLY_NCRYPT_KEY_FLAG,
        CRYPT_ACQUIRE_PREFER_NCRYPT_KEY_FLAG,
        CRYPT_ACQUIRE_PREFER_NCRYPT_KEY_FLAG | CRYPT_ACQUIRE_SILENT_FLAG,
    ]
    .iter()
    .any(|flags| {
        // SAFETY: punteros a variables locales; `ctx` es un contexto válido.
        unsafe {
            wc::CryptAcquireCertificatePrivateKey(
                ctx.0,
                *flags,
                null(),
                &mut key,
                &mut spec,
                &mut caller_free,
            ) != 0
        }
    });
    if !acquired {
        return Err(DomainError::internal("No se pudo obtener la llave privada"));
    }

    let result = match spec {
        CERT_NCRYPT_KEY_SPEC => {
            sign_cng(key, pin, algorithm, digest, is_ec).map(|s| (s, Engine::Cng))
        }
        AT_KEYEXCHANGE | AT_SIGNATURE => {
            sign_capi(key, spec, pin, algorithm, digest).map(|s| (s, Engine::Capi))
        }
        other => Err(DomainError::internal(format!(
            "keySpec no soportado: {other}"
        ))),
    };

    if caller_free != 0 {
        // SAFETY: liberamos el handle con la función que corresponde a su tipo.
        unsafe {
            if spec == CERT_NCRYPT_KEY_SPEC {
                wc::NCryptFreeObject(key);
            } else {
                wc::CryptReleaseContext(key, 0);
            }
        }
    }
    result
}

fn sign_cng(
    key: usize,
    pin: &str,
    algorithm: DigestAlgorithm,
    digest: &[u8],
    is_ec: bool,
) -> Result<Vec<u8>> {
    if !pin.is_empty() {
        let prop = wide("SmartCardPin");
        let value = wide(pin);
        // SAFETY: buffers UTF-16 terminados en NUL; el tamaño incluye el NUL.
        unsafe {
            wc::NCryptSetProperty(
                key,
                prop.as_ptr(),
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
                0,
            )
        };
    }
    let alg_name = wide(match algorithm {
        DigestAlgorithm::Sha256 => "SHA256",
        DigestAlgorithm::Sha384 => "SHA384",
        DigestAlgorithm::Sha512 => "SHA512",
    });
    let padding = wc::BCRYPT_PKCS1_PADDING_INFO {
        pszAlgId: alg_name.as_ptr(),
    };
    let (pad_ptr, flags): (*const c_void, u32) = if is_ec {
        (null(), 0)
    } else {
        (
            (&padding as *const wc::BCRYPT_PKCS1_PADDING_INFO).cast(),
            NCRYPT_PAD_PKCS1_FLAG,
        )
    };

    let mut len: u32 = 0;
    // SAFETY: primera llamada solo para obtener el tamaño (salida nula).
    let rc = unsafe {
        wc::NCryptSignHash(
            key,
            pad_ptr,
            digest.as_ptr(),
            digest.len() as u32,
            null_mut(),
            0,
            &mut len,
            flags,
        )
    };
    if rc != 0 {
        return Err(DomainError::internal(format!(
            "NCryptSignHash falló: 0x{:08X}",
            rc as u32
        )));
    }
    let mut sig = vec![0u8; len as usize];
    // SAFETY: `sig` tiene `len` bytes; `padding` y `alg_name` viven durante la llamada.
    let rc = unsafe {
        wc::NCryptSignHash(
            key,
            pad_ptr,
            digest.as_ptr(),
            digest.len() as u32,
            sig.as_mut_ptr(),
            len,
            &mut len,
            flags,
        )
    };
    if rc != 0 {
        return Err(DomainError::internal(format!(
            "NCryptSignHash falló: 0x{:08X}",
            rc as u32
        )));
    }
    sig.truncate(len as usize);
    Ok(sig)
}

fn sign_capi(
    prov: usize,
    spec: u32,
    pin: &str,
    algorithm: DigestAlgorithm,
    digest: &[u8],
) -> Result<Vec<u8>> {
    if !pin.is_empty() {
        let mut bytes = pin.as_bytes().to_vec();
        bytes.push(0);
        let param = if spec == AT_SIGNATURE {
            PP_SIGNATURE_PIN
        } else {
            PP_KEYEXCHANGE_PIN
        };
        // SAFETY: PIN ASCII terminado en NUL.
        unsafe { wc::CryptSetProvParam(prov, param, bytes.as_ptr(), 0) };
    }
    let alg_id = match algorithm {
        DigestAlgorithm::Sha256 => wc::CALG_SHA_256,
        DigestAlgorithm::Sha384 => wc::CALG_SHA_384,
        DigestAlgorithm::Sha512 => wc::CALG_SHA_512,
    };
    let mut hash: usize = 0;
    // SAFETY: `hash` es una variable local.
    if unsafe { wc::CryptCreateHash(prov, alg_id, 0, 0, &mut hash) } == 0 {
        // Python caía a SHA-1/MD5 con un digest SHA-256, lo que nunca funcionó.
        return Err(DomainError::unavailable(format!(
            "El proveedor CAPI de este certificado no soporta {algorithm:?}"
        )));
    }
    let result = (|| {
        // SAFETY: `digest` tiene la longitud del algoritmo de `hash`.
        if unsafe { wc::CryptSetHashParam(hash, HP_HASHVAL, digest.as_ptr(), 0) } == 0 {
            return Err(DomainError::internal("CryptSetHashParam falló"));
        }
        let mut len: u32 = 0;
        // SAFETY: consulta de tamaño.
        unsafe { wc::CryptSignHashW(hash, spec, null(), 0, null_mut(), &mut len) };
        let mut sig = vec![0u8; len as usize];
        // SAFETY: `sig` tiene `len` bytes.
        if unsafe { wc::CryptSignHashW(hash, spec, null(), 0, sig.as_mut_ptr(), &mut len) } == 0 {
            return Err(DomainError::internal("CryptSignHash falló"));
        }
        sig.truncate(len as usize);
        // CAPI devuelve la firma en little-endian; PKCS#1 la espera big-endian.
        sig.reverse();
        Ok(sig)
    })();
    // SAFETY: handle creado por CryptCreateHash.
    unsafe { wc::CryptDestroyHash(hash) };
    result
}

// ---------------------------------------------------------------------------
// Foco para el diálogo de PIN
// ---------------------------------------------------------------------------

unsafe extern "system" fn collect_visible(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` apunta al Vec que pasa `visible_windows`.
    unsafe {
        if wm::IsWindowVisible(hwnd) != 0 {
            (*(lparam as *mut Vec<isize>)).push(hwnd as isize);
        }
    }
    1
}

fn visible_windows() -> Vec<isize> {
    let mut out: Vec<isize> = Vec::new();
    // SAFETY: el callback solo escribe en `out`, que vive durante la llamada.
    unsafe { wm::EnumWindows(Some(collect_visible), &mut out as *mut Vec<isize> as LPARAM) };
    out
}

/// El agente corre sin ventana, así que Windows no deja que el diálogo de PIN
/// (que vive en otro proceso) pase al frente: solo parpadea en la barra de
/// tareas. Mientras dura la firma, a cada ventana **nueva** de otro proceso se
/// le concede el foco una sola vez (insistir rompía el diálogo con NTE_PERM).
pub fn pump_foreground(stop: &std::sync::atomic::AtomicBool) {
    use std::collections::HashSet;
    use std::sync::atomic::Ordering;
    let own_pid = std::process::id();
    let mut known: HashSet<isize> = visible_windows().into_iter().collect();
    let mut handled: HashSet<u32> = HashSet::from([own_pid]);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !stop.load(Ordering::Relaxed) && std::time::Instant::now() < deadline {
        // SAFETY: llamadas sin precondiciones sobre handles de ventana que
        // acabamos de enumerar (si se cerraron, fallan sin efectos).
        unsafe {
            wm::AllowSetForegroundWindow(u32::MAX);
            for hwnd in visible_windows() {
                if !known.insert(hwnd) {
                    continue;
                }
                let mut pid: u32 = 0;
                wm::GetWindowThreadProcessId(hwnd as HWND, &mut pid);
                if !handled.insert(pid) {
                    continue;
                }
                wm::AllowSetForegroundWindow(pid);
                // Una pulsación real de ALT reinicia el bloqueo de foco de Windows.
                keybd_event(VK_MENU as u8, 0, 0, 0);
                keybd_event(VK_MENU as u8, 0, KEYEVENTF_KEYUP, 0);
                wm::SetForegroundWindow(hwnd as HWND);
                wm::BringWindowToTop(hwnd as HWND);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
}
