//! gRPC adapter for the desktop agent (`serve`, loopback + per-session bearer token file); `convert` and `error` are reused by tramitedoc-api.

mod auth;
mod certificates;
pub mod convert;
mod desktop;
pub mod error;
mod signing;
mod system;

use std::future::Future;
use std::time::Duration;

use td_application::{CertificateUseCases, DesktopUseCases, SigningUseCases, ValidationUseCases};
use td_proto::v1::certificate_service_server::CertificateServiceServer;
use td_proto::v1::desktop_service_server::DesktopServiceServer;
use td_proto::v1::document_service_server::DocumentServiceServer;
use td_proto::v1::signing_service_server::SigningServiceServer;
use td_proto::v1::system_service_server::SystemServiceServer;
use tokio::net::TcpListener;
use tokio_stream::wrappers::TcpListenerStream;
use tracing::info;

pub use auth::BearerAuth;
pub use certificates::CertificateApi;
pub use desktop::DesktopApi;
pub use signing::{DocumentApi, SigningApi};
pub use system::SystemApi;

/// Message size limit (documented in `common.proto`).
pub const MAX_MESSAGE_BYTES: usize = 32 * 1024 * 1024;

/// Serves gRPC on `listener` until `shutdown` resolves; all services but health/reflection require the bearer token.
pub async fn serve(
    listener: TcpListener,
    app: DesktopUseCases,
    certs: CertificateUseCases,
    signing: SigningUseCases,
    validation: ValidationUseCases,
    token: String,
    shutdown: impl Future<Output = ()>,
) -> Result<(), tonic::transport::Error> {
    let auth = BearerAuth::new(token);

    let (health, health_service) = tonic_health::server::health_reporter();
    health.set_serving::<SystemServiceServer<SystemApi>>().await;
    health
        .set_serving::<DesktopServiceServer<DesktopApi>>()
        .await;

    let reflection = tonic_reflection::server::Builder::configure()
        .register_encoded_file_descriptor_set(td_proto::v1::FILE_DESCRIPTOR_SET)
        .build_v1()
        .expect("descriptor generado en compilación");

    let system = SystemServiceServer::new(SystemApi::new(app.clone()))
        .max_decoding_message_size(MAX_MESSAGE_BYTES)
        .max_encoding_message_size(MAX_MESSAGE_BYTES);
    let desktop = DesktopServiceServer::new(DesktopApi::new(app))
        .max_decoding_message_size(MAX_MESSAGE_BYTES)
        .max_encoding_message_size(MAX_MESSAGE_BYTES);
    let certificates = CertificateServiceServer::new(CertificateApi::new(certs))
        .max_decoding_message_size(MAX_MESSAGE_BYTES)
        .max_encoding_message_size(MAX_MESSAGE_BYTES);
    let signing_svc = SigningServiceServer::new(SigningApi::new(signing.clone()))
        .max_decoding_message_size(MAX_MESSAGE_BYTES)
        .max_encoding_message_size(MAX_MESSAGE_BYTES);
    let documents = DocumentServiceServer::new(DocumentApi::new(signing, validation))
        .max_decoding_message_size(MAX_MESSAGE_BYTES)
        .max_encoding_message_size(MAX_MESSAGE_BYTES);

    if let Ok(addr) = listener.local_addr() {
        info!("Servidor gRPC escuchando en {addr}");
    }
    tonic::transport::Server::builder()
        .timeout(Duration::from_secs(300))
        .add_service(health_service)
        .add_service(reflection)
        .add_service(tonic::service::interceptor::InterceptedService::new(
            system,
            auth.clone(),
        ))
        .add_service(tonic::service::interceptor::InterceptedService::new(
            desktop,
            auth.clone(),
        ))
        .add_service(tonic::service::interceptor::InterceptedService::new(
            certificates,
            auth.clone(),
        ))
        .add_service(tonic::service::interceptor::InterceptedService::new(
            signing_svc,
            auth.clone(),
        ))
        .add_service(tonic::service::interceptor::InterceptedService::new(
            documents, auth,
        ))
        .serve_with_incoming_shutdown(TcpListenerStream::new(listener), shutdown)
        .await
}
