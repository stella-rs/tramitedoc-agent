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
    let (app, certs, signing, validation) = (
        agent.app.clone(),
        agent.certs.clone(),
        agent.signing.clone(),
        agent.validation.clone(),
    );
    tokio::spawn(td_grpc::serve(
        listener,
        app,
        certs,
        signing,
        validation,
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
        agent.signing.clone(),
        agent.validation.clone(),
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

#[tokio::test]
async fn signing_service_signs_and_lists() {
    use td_proto::v1::document_service_client::DocumentServiceClient;
    use td_proto::v1::signing_service_client::SigningServiceClient;
    use td_proto::v1::*;

    let (addr, agent) = start().await;
    let http = common::serve_testdata().await;
    let pdf = std::fs::read(common::repo_root().join("testdata/pdf/source/a4-3p.pdf")).unwrap();
    let mut signing = SigningServiceClient::connect(addr.clone()).await.unwrap();
    let resp = signing
        .sign_document(authed(SignDocumentRequest {
            document: Some(DocumentSource {
                source: Some(document_source::Source::Content(pdf)),
                filename: "grpc.pdf".into(),
            }),
            signer: Some(SignerRef {
                signer: Some(signer_ref::Signer::Pkcs12(Pkcs12Signer {
                    source: Some(pkcs12_signer::Source::Url(format!("{http}/fau.pfx"))),
                    password: "prueba123".into(),
                })),
            }),
            appearance: Some(sign_document_request::Appearance::VistoBueno(
                VistoBuenoAppearance {
                    position: None,
                    pages: Some(PageSelection {
                        mode: PageMode::List.into(),
                        pages: vec![1, 3],
                    }),
                    order: 0,
                },
            )),
            reason: "Doy V° B°".into(),
            ..Default::default()
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(resp.field_names, ["VistoDigital1", "VistoDigital2"]);
    assert_eq!((resp.pages_stamped, resp.level()), (2, PadesLevel::BB));
    let signed = resp.document.unwrap();
    assert_eq!(signed.filename, "grpc[F].pdf");

    let mut documents = DocumentServiceClient::connect(addr).await.unwrap();
    let list = documents
        .list_signatures(authed(ListSignaturesRequest {
            document: Some(DocumentSource {
                source: Some(document_source::Source::Content(signed.content)),
                filename: String::new(),
            }),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(list.signatures.len(), 2);
    assert_eq!(list.signatures[0].kind(), SignatureKind::VistoBueno);
    assert_eq!(
        (
            list.signatures[0].signer_name.as_str(),
            list.signatures[0].dni.as_str()
        ),
        ("TESTER QUISPE MARIA", "87654321")
    );
    assert!(list.signatures[0].signing_time.is_some());

    // Validación: íntegra y de confianza (CA de prueba); alterada, inválida.
    let mut content = std::fs::read(agent.docs.join("TEMP/grpc[F].pdf")).unwrap();
    let ok = documents
        .validate_document(authed(ValidateDocumentRequest {
            document: Some(DocumentSource {
                source: Some(document_source::Source::Content(content.clone())),
                filename: String::new(),
            }),
        }))
        .await
        .unwrap()
        .into_inner();
    assert!(
        ok.valid
            && ok
                .signatures
                .iter()
                .all(|s| s.intact && s.signature_valid && s.trusted),
        "{ok:?}"
    );
    assert_eq!(ok.signatures[0].coverage(), Coverage::EntireRevision);
    assert_eq!(ok.signatures[1].coverage(), Coverage::EntireFile);
    let i = content.windows(8).position(|w| w == b"Pagina 1").unwrap();
    content[i] = b'X';
    let bad = documents
        .validate_document(authed(ValidateDocumentRequest {
            document: Some(DocumentSource {
                source: Some(document_source::Source::Content(content)),
                filename: String::new(),
            }),
        }))
        .await
        .unwrap()
        .into_inner();
    assert!(!bad.valid && !bad.signatures[0].intact, "{bad:?}");
}
