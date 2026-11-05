//! Utilidades X.509 puras (sin red, disco ni APIs del SO).
//!
//! Reproducen el comportamiento del agente Python (`cryptography` +
//! `signature/derutil.py`, `certificates/*.py`, `tsl.py`), porque el SGD
//! muestra y compara esos valores tal cual.

pub mod cert;
pub mod der;
pub mod der_util;
pub mod dni;
pub mod ecdsa;
pub mod filters;
pub mod models;
pub mod name;
pub mod ocsp;
pub mod path;
pub mod tsl;
pub mod verify;

pub use cert::ParsedCert;
