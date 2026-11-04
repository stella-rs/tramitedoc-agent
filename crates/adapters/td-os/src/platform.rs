//! Nombres de plataforma compatibles con el agente Python.

/// Valor de `platform.system().lower()` en Python: "windows" | "darwin" | "linux".
///
/// Ojo: `std::env::consts::OS` devuelve "macos", no "darwin".
pub fn python_platform() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    }
}

/// Aproximación a `platform.machine()` de Python.
pub fn python_machine() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "AMD64",
        ("windows", "aarch64") => "ARM64",
        ("macos", "aarch64") => "arm64",
        (_, arch) => arch,
    }
}
