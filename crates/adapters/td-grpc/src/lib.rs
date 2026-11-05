//! Adaptador gRPC: agente de escritorio (`serve`) y servidor (`server::api_routes`).
//!
//! Escucha solo en loopback y exige `authorization: Bearer <token>` en cada
//! llamada (salvo `grpc.health.v1` y reflection). El token se genera al
//! iniciar y se guarda en un archivo que solo puede leer el usuario; los
//! clientes locales (p. ej. `tramitedoc-gui`) lo leen de ahí.

mod certificates;
mod desktop;
mod error;
pub mod server;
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
use tonic::service::Interceptor;
use tonic::{Request, Status};
use tracing::info;

pub use certificates::CertificateApi;
pub use desktop::DesktopApi;
pub use signing::{DocumentApi, SigningApi};
pub use system::SystemApi;

/// Límite de mensaje (documentado en `common.proto`).
pub const MAX_MESSAGE_BYTES: usize = 32 * 1024 * 1024;

/// Verifica `authorization: Bearer <token>`.
#[derive(Clone)]
pub struct BearerAuth {
    expected: String,
}

impl BearerAuth {
    pub fn new(token: impl Into<String>) -> Self {
        Self {
            expected: format!("Bearer {}", token.into()),
        }
    }
}

impl Interceptor for BearerAuth {
    fn call(&mut self, req: Request<()>) -> Result<Request<()>, Status> {
        let given = req
            .metadata()
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if constant_time_eq(given.as_bytes(), self.expected.as_bytes()) {
            Ok(req)
        } else {
            Err(Status::unauthenticated(
                "token de sesión inválido o ausente",
            ))
        }
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Atiende gRPC en `listener` hasta que `shutdown` se resuelva.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bearer() {
        let mut auth = BearerAuth::new("abc");
        let mut ok = Request::new(());
        ok.metadata_mut()
            .insert("authorization", "Bearer abc".parse().unwrap());
        assert!(auth.call(ok).is_ok());
        let mut bad = Request::new(());
        bad.metadata_mut()
            .insert("authorization", "Bearer abd".parse().unwrap());
        assert_eq!(
            auth.call(bad).unwrap_err().code(),
            tonic::Code::Unauthenticated
        );
        assert!(auth.call(Request::new(())).is_err());
    }
}
