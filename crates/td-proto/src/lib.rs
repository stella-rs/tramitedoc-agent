//! gRPC contracts (`tramitedoc.v1`) generated at build time, used by `td-grpc` and Rust clients (Tauri GUI).

pub mod v1 {
    #![allow(clippy::all)]
    tonic::include_proto!("tramitedoc.v1");

    /// Descriptor for `tonic-reflection`.
    pub const FILE_DESCRIPTOR_SET: &[u8] =
        tonic::include_file_descriptor_set!("tramitedoc_descriptor");
}
