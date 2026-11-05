//! Almacén "MY" de Windows como `CertificateStore` (`certificates/windows.py`).
//!
//! En Windows el DNIe también llega por aquí, a través del minidriver de
//! RENIEC. La firma usa CNG y, para proveedores antiguos, CAPI.

#[cfg(windows)]
mod ffi;
#[cfg(windows)]
mod imp;

#[cfg(windows)]
pub use imp::WindowsStore;
