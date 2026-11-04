#![allow(unsafe_code)] // solo para fijar PROTOC antes de invocar protoc

use std::env;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // protoc del sistema si existe; si no, el vendorizado (no hay que instalar nada).
    if env::var_os("PROTOC").is_none() {
        let protoc = protoc_bin_vendored::protoc_bin_path()?;
        // SAFETY: build script de un solo hilo, antes de lanzar procesos.
        unsafe { env::set_var("PROTOC", protoc) };
    }

    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?).join("../../proto");
    let out_dir = PathBuf::from(env::var("OUT_DIR")?);
    let protos = [
        "common",
        "system",
        "certificates",
        "signing",
        "documents",
        "desktop",
        "admin",
    ]
    .map(|f| root.join(format!("tramitedoc/v1/{f}.proto")));

    tonic_prost_build::configure()
        .file_descriptor_set_path(out_dir.join("tramitedoc_descriptor.bin"))
        .compile_protos(&protos, std::slice::from_ref(&root))?;

    println!("cargo:rerun-if-changed={}", root.display());
    Ok(())
}
