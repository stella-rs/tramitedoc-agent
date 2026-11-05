use prost_types::Timestamp;
use td_application::CertificateUseCases;
use td_domain::model::{CertificateDer, CertificateInfo};
use td_proto::v1::certificate_service_server::CertificateService;
use td_proto::v1::{
    Certificate, CertificateSource, GetCertificateRequest, GetCertificateResponse,
    ListCertificatesRequest, ListCertificatesResponse,
};
use td_x509::ParsedCert;
use tonic::{Request, Response, Status};

use crate::error::to_status;

pub struct CertificateApi {
    certs: CertificateUseCases,
}

impl CertificateApi {
    pub fn new(certs: CertificateUseCases) -> Self {
        Self { certs }
    }

    async fn to_proto(
        &self,
        info: Option<&CertificateInfo>,
        der: &CertificateDer,
    ) -> Result<Certificate, Status> {
        let cert = ParsedCert::from_der(&der.0).map_err(to_status)?;
        let ts = |secs: i64| {
            Some(Timestamp {
                seconds: secs,
                nanos: 0,
            })
        };
        let source = match info.map(|i| i.source.as_str()).unwrap_or("") {
            s if s.starts_with("dnie") => CertificateSource::Dnie,
            "macos-keychain" => CertificateSource::MacosKeychain,
            "windows-capi-my-store" => CertificateSource::WindowsStore,
            _ => CertificateSource::Unspecified,
        };
        Ok(Certificate {
            id: info.map(|i| i.id.clone()).unwrap_or_default(),
            subject: cert.subject_rfc4514(),
            issuer: cert.issuer_rfc4514(),
            serial_number: cert.serial_decimal(),
            not_before: ts(cert.not_before()),
            not_after: ts(cert.not_after()),
            common_name: cert.common_name(),
            is_valid: info.map(|i| i.is_valid).unwrap_or(false),
            source: source.into(),
            dni: info.map(|i| i.dni.clone()).unwrap_or_default(),
            issuer_accredited: self.certs.issuer_accredited(der).await,
            signature_algorithm: cert.signature_hash_name(),
            der: der.0.clone(),
        })
    }
}

#[tonic::async_trait]
impl CertificateService for CertificateApi {
    async fn list_certificates(
        &self,
        req: Request<ListCertificatesRequest>,
    ) -> Result<Response<ListCertificatesResponse>, Status> {
        let infos = self
            .certs
            .list(&req.into_inner().can)
            .await
            .map_err(to_status)?;
        let mut certificates = Vec::with_capacity(infos.len());
        for info in &infos {
            certificates.push(self.to_proto(Some(info), &info.der).await?);
        }
        Ok(Response::new(ListCertificatesResponse { certificates }))
    }

    async fn get_certificate(
        &self,
        req: Request<GetCertificateRequest>,
    ) -> Result<Response<GetCertificateResponse>, Status> {
        let id = req.into_inner().certificate_id;
        if id.is_empty() {
            return Err(Status::invalid_argument("certificate_id es requerido"));
        }
        let der = self.certs.find(&id).await.map_err(to_status)?;
        let mut cert = self.to_proto(None, &der).await?;
        cert.id = id;
        Ok(Response::new(GetCertificateResponse {
            certificate: Some(cert),
        }))
    }
}
