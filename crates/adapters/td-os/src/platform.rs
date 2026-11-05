//! Platform names compatible with 1.x.

/// Python's `platform.system().lower()`: "windows" | "darwin" | "linux" (note `std::env::consts::OS` says "macos", not "darwin").
pub fn python_platform() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    }
}

/// Approximation of Python's `platform.machine()`.
pub fn python_machine() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "AMD64",
        ("windows", "aarch64") => "ARM64",
        ("macos", "aarch64") => "arm64",
        (_, arch) => arch,
    }
}
