//! Windows "MY" store as a `CertificateStore` (`certificates/windows.py`); DNIe arrives here via the RENIEC minidriver, signing via CNG or legacy CAPI.

#[cfg(windows)]
mod ffi;
#[cfg(windows)]
mod imp;

#[cfg(windows)]
pub use imp::WindowsStore;
