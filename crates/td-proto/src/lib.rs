//! Contratos gRPC de tramitedoc (`tramitedoc.v1`), generados en compilación.
//!
//! Lo usan los adaptadores `td-grpc` (servidor) y cualquier cliente Rust,
//! por ejemplo el lado nativo de `tramitedoc-gui` (Tauri).

pub mod v1 {
    #![allow(clippy::all)]
    tonic::include_proto!("tramitedoc.v1");

    /// Descriptor para `tonic-reflection`.
    pub const FILE_DESCRIPTOR_SET: &[u8] =
        tonic::include_file_descriptor_set!("tramitedoc_descriptor");
}
