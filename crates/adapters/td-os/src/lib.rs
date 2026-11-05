//! Adaptadores de salida hacia el sistema operativo.

pub mod clock;
pub mod convert;
pub mod files;
pub mod launcher;
pub mod machine;
pub mod platform;
pub mod random;
pub mod sign_apps;
pub mod windows;

pub use clock::SystemClock;
pub use convert::OfficeConverter;
pub use files::LocalFileStore;
pub use launcher::SystemLauncher;
pub use machine::SystemMachineInfo;
pub use random::OsRandom;
pub use sign_apps::SignAppScanner;
