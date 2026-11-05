//! Windows: icono y metadatos de versión del ejecutable (lo que hacía
//! `installers/windows/version_info.txt` con PyInstaller).

fn main() {
    println!("cargo:rerun-if-changed=../../installers/windows/icon.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // Ruta absoluta: rc.exe resuelve las relativas desde OUT_DIR.
        let icon = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../installers/windows/icon.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon(icon.to_str().expect("ruta UTF-8"))
            .set("CompanyName", "Gobierno Regional de Ayacucho - OTIC")
            .set(
                "FileDescription",
                "Tramitedoc Agent - agente de firma digital de documentos",
            )
            .set("ProductName", "Tramitedoc Agent")
            .set("InternalName", "tramitedoc-agent")
            .set("OriginalFilename", "tramitedoc-agent.exe")
            .set("LegalCopyright", "Gobierno Regional de Ayacucho - OTIC");
        res.compile()
            .expect("recursos de Windows (rc.exe del Windows SDK)");
    }
}
