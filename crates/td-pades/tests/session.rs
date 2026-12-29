//! `SigningSession` signs many pages reading the PDF once; the result must be the one of signing page by page.

use std::path::PathBuf;

use td_domain::model::{CertificateDer, DigestAlgorithm};
use td_domain::ports::{BoxFuture, Signer};
use td_domain::{DomainError, Result};
use td_pades::{
    Appearance, Image, PdfDocument, SignatureSpec, SigningSession, SigningTime, StandardFont,
    sign_pdf,
};
use td_pkcs12::Pkcs12Signer;

fn test_file(path: &str) -> Vec<u8> {
    std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../test")
            .join(path),
    )
    .unwrap()
}

fn signer() -> Pkcs12Signer {
    Pkcs12Signer::from_pkcs12(&test_file("pki/fir.p12"), "prueba123").unwrap()
}

/// Stamp with a font and a logo with transparency (the logo is embedded once and reused).
fn spec(n: usize, page_index: usize) -> SignatureSpec {
    SignatureSpec {
        field_name: format!("FirmaDigital{n}"),
        page_index,
        rect: [400.123_4, 760.0, 580.0, 800.567_8],
        appearance: Appearance {
            content: b"q 40 0 0 40 0 0 cm /Im0 Do Q".to_vec(),
            fonts: vec![StandardFont {
                resource: "F0".into(),
                base_font: "Helvetica".into(),
            }],
            images: vec![(
                "Im0".into(),
                Image {
                    width: 2,
                    height: 1,
                    rgb: vec![255, 0, 0, 0, 0, 255].into(),
                    alpha: Some(vec![255, 128].into()),
                },
            )],
            ..Appearance::empty(180.0, 40.0)
        },
        reason: "Soy el autor (ñ)".into(),
        location: "Firma (Rust)".into(),
        contact_info: "firma@example.gob.pe".into(),
        time: SigningTime {
            unix: 1_778_100_837,
            utc_offset_minutes: -300,
        },
    }
}

#[tokio::test]
async fn same_bytes_as_signing_page_by_page() {
    let signer = signer();
    let mut documents = 0;
    for name in [
        "a4-1p",
        "a4-3p",
        "a4-form",
        "a4-rotated",
        "a4-utf8",
        "sgd-memorandum-multiple",
        "sgd-oficio",
    ] {
        let original = test_file(&format!("pdf/{name}.pdf"));
        let mut session = SigningSession::new(PdfDocument::parse(&original).unwrap());
        let mut one_by_one = original.clone();
        let pages = PdfDocument::parse(&original).unwrap().page_count();
        // Two rounds: the second one finds the fields and the logo of the first.
        for n in 0..pages * 2 {
            let spec = spec(n + 1, n % pages);
            session = session.sign(&spec, &signer, None).await.unwrap();
            one_by_one = sign_pdf(&one_by_one, &spec, &signer, None).await.unwrap();
        }
        assert!(
            session.into_bytes() == one_by_one,
            "{name}: cambian los bytes"
        );
        assert!(
            one_by_one.starts_with(&original),
            "{name}: no es incremental"
        );
        let fields = PdfDocument::parse(&one_by_one).unwrap().signature_fields();
        assert!(fields.len() >= pages * 2, "{name}");
        documents += 1;
    }
    assert_eq!(documents, 7);
}

#[tokio::test]
async fn a_missing_page_is_an_error() {
    let session = SigningSession::new(PdfDocument::parse(&test_file("pdf/a4-1p.pdf")).unwrap());
    let error = session.sign(&spec(1, 7), &signer(), None).await.err();
    assert!(error.unwrap().to_string().contains("página 8"));
}

/// Card removed, wrong PIN…
struct Broken(Pkcs12Signer);

impl Signer for Broken {
    fn certificate_chain(&self) -> &[CertificateDer] {
        self.0.certificate_chain()
    }
    fn sign_digest<'a>(
        &'a self,
        _: DigestAlgorithm,
        _: &'a [u8],
    ) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(async { Err(DomainError::unavailable("tarjeta retirada")) })
    }
}

#[tokio::test]
async fn a_failed_signature_leaves_no_document() {
    let session = SigningSession::new(PdfDocument::parse(&test_file("pdf/a4-3p.pdf")).unwrap());
    let session = session.sign(&spec(1, 0), &signer(), None).await.unwrap();
    // The session is consumed: the half-written revision can't be taken out.
    let error = session
        .sign(&spec(2, 1), &Broken(signer()), None)
        .await
        .err();
    assert!(error.unwrap().to_string().contains("tarjeta retirada"));
}
