//! gRPC de punta a punta: token, SystemService y DesktopService.

mod common;

use td_proto::v1::desktop_service_client::DesktopServiceClient;
use td_proto::v1::system_service_client::SystemServiceClient;
use td_proto::v1::{
    GetInfoRequest, ReadDocumentRequest, SaveDocumentRequest, StoredFile, save_document_request,
};
use tonic::Request;

const TOKEN: &str = "token-de-prueba";

async fn start() -> (String, common::TestAgent) {
    let agent = common::test_agent();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let (app, certs) = (agent.app.clone(), agent.certs.clone());
    tokio::spawn(td_grpc::serve(
        listener,
        app,
        certs,
        TOKEN.into(),
        std::future::pending(),
    ));
    (addr, agent)
}

fn authed<T>(msg: T) -> Request<T> {
    let mut r = Request::new(msg);
    r.metadata_mut()
        .insert("authorization", format!("Bearer {TOKEN}").parse().unwrap());
    r
}

#[tokio::test]
async fn requires_token() {
    let (addr, _agent) = start().await;
    let mut client = SystemServiceClient::connect(addr).await.unwrap();
    let err = client.get_info(GetInfoRequest {}).await.unwrap_err();
    assert_eq!(err.code(), tonic::Code::Unauthenticated);
    let info = client
        .get_info(authed(GetInfoRequest {}))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        (info.mode.as_str(), info.version.as_str()),
        ("agent", "0.1.0")
    );
}

#[tokio::test]
async fn save_then_read_document() {
    let (addr, agent) = start().await;
    let mut client = DesktopServiceClient::connect(addr).await.unwrap();
    let dest = StoredFile {
        subfolder: "TEMP".into(),
        filename: "g.pdf".into(),
    };
    let saved = client
        .save_document(authed(SaveDocumentRequest {
            source: Some(save_document_request::Source::Content(
                b"%PDF-1.7 prueba".to_vec(),
            )),
            destination: Some(dest.clone()),
            open: true,
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        saved.path,
        agent.docs.join("TEMP").join("g.pdf").display().to_string()
    );
    assert_eq!(agent.opened.lock().unwrap().len(), 1);

    let doc = client
        .read_document(authed(ReadDocumentRequest { file: Some(dest) }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(doc.document.unwrap().content, b"%PDF-1.7 prueba");

    let missing = StoredFile {
        subfolder: "TEMP".into(),
        filename: "nope.pdf".into(),
    };
    let err = client
        .read_document(authed(ReadDocumentRequest {
            file: Some(missing),
        }))
        .await
        .unwrap_err();
    assert_eq!(err.code(), tonic::Code::NotFound);

    let escape = StoredFile {
        subfolder: "../..".into(),
        filename: "x".into(),
    };
    let err = client
        .read_document(authed(ReadDocumentRequest { file: Some(escape) }))
        .await
        .unwrap_err();
    assert_eq!(err.code(), tonic::Code::InvalidArgument);
}

#[tokio::test]
async fn certificate_service_with_simulated_dnie() {
    use rsa::pkcs8::DecodePrivateKey;
    use std::sync::Arc;
    use td_proto::v1::certificate_service_client::CertificateServiceClient;
    use td_proto::v1::{CertificateSource, GetCertificateRequest, ListCertificatesRequest};

    let pki = common::repo_root().join("testdata/pki");
    let key = rsa::RsaPrivateKey::from_pkcs8_pem(
        &std::fs::read_to_string(pki.join("fir.key.pem")).unwrap(),
    )
    .unwrap();
    let pem = std::fs::read_to_string(pki.join("fir.pem")).unwrap();
    let der = {
        use base64::Engine;
        let b64: String = pem.lines().filter(|l| !l.starts_with("-----")).collect();
        base64::engine::general_purpose::STANDARD
            .decode(b64)
            .unwrap()
    };
    let card_der = der.clone();
    let opener = Arc::new(
        move || -> td_domain::Result<Box<dyn td_dnie::CardTransport + Send>> {
            Ok(Box::new(td_dnie::sim::SimulatedCard::v2(
                card_der.clone(),
                key.clone(),
            )))
        },
    );
    let store = td_dnie::DnieStore::with_opener(opener, Arc::new(td_os::SystemClock));
    let agent = common::test_agent_with_stores(vec![Arc::new(store)]);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(td_grpc::serve(
        listener,
        agent.app.clone(),
        agent.certs.clone(),
        TOKEN.into(),
        std::future::pending(),
    ));

    let mut client = CertificateServiceClient::connect(addr).await.unwrap();
    let list = client
        .list_certificates(authed(ListCertificatesRequest { can: String::new() }))
        .await
        .unwrap()
        .into_inner();
    let cert = &list.certificates[0];
    assert_eq!(
        (
            cert.id.as_str(),
            cert.serial_number.as_str(),
            cert.dni.as_str()
        ),
        ("12345678-1001", "4097", "12345678")
    );
    assert_eq!(cert.source(), CertificateSource::Dnie);
    assert_eq!(cert.signature_algorithm, "sha256");
    assert_eq!(cert.der, der);
    assert!(!cert.issuer_accredited, "sin TSL no se declara acreditado");

    let got = client
        .get_certificate(authed(GetCertificateRequest {
            certificate_id: "12345678-1001".into(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(got.certificate.unwrap().der, der);
    let err = client
        .get_certificate(authed(GetCertificateRequest {
            certificate_id: String::new(),
        }))
        .await
        .unwrap_err();
    assert_eq!(err.code(), tonic::Code::InvalidArgument);
}
