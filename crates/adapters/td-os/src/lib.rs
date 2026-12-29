//! Outbound adapters to the operating system.

pub mod clock;
pub mod confirm;
pub mod convert;
pub mod files;
pub mod journal;
pub mod launcher;
pub mod machine;
pub mod platform;
pub mod random;
pub mod sign_apps;
pub mod sites;
pub mod update;
pub mod windows;

pub use clock::SystemClock;
pub use confirm::OsConfirmer;
pub use convert::OfficeConverter;
pub use files::LocalFileStore;
pub use journal::JsonlJournal;
pub use launcher::SystemLauncher;
pub use machine::SystemMachineInfo;
pub use random::OsRandom;
pub use sign_apps::SignAppScanner;
pub use sites::FileSites;
