//! Keychain de macOS como `CertificateStore` (`certificates/macos.py`).
//!
//! macOS pide la autorización por su cuenta (contraseña de sesión o Touch ID),
//! así que el PIN no se usa.

#[cfg(target_os = "macos")]
mod imp;

#[cfg(target_os = "macos")]
pub use imp::KeychainStore;
