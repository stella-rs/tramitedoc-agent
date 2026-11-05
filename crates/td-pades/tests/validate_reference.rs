//! The Rust validator against the committed reference (testdata/test/out, signed by 2.x with the test PKI).

use std::path::PathBuf;

use td_pades::validate::{self, Context, Coverage, Revocation};
use td_x509::ParsedCert;

fn testdata() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata")
}

fn root() -> ParsedCert {
    use base64::Engine;
    let pem = std::fs::read_to_string(testdata().join("test/pki/root-ca.pem")).unwrap();
    let b64: String = pem.lines().filter(|l| !l.starts_with("-----")).collect();
    ParsedCert::from_der(
        &base64::engine::general_purpose::STANDARD
            .decode(b64)
            .unwrap(),
    )
    .unwrap()
}

fn ctx() -> Context<'static> {
    Context {
        anchors: vec![root()],
        network: None,
        now: 1_800_000_000,
    }
}

#[tokio::test]
async fn every_reference_signature_is_valid_and_trusted() {
    let mut total = 0;
    for entry in std::fs::read_dir(testdata().join("test/out"))
        .unwrap()
        .flatten()
    {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "pdf") {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        let results = validate::validate(&bytes, &ctx()).await.unwrap();
        assert!(!results.is_empty(), "{path:?}");
        for (i, r) in results.iter().enumerate() {
            total += 1;
            assert!(
                r.valid() && r.trusted,
                "{path:?} {}: {:?}",
                r.field_name,
                r.problems
            );
            let last = i == results.len() - 1;
            assert_eq!(
                r.coverage,
                if last {
                    Coverage::EntireFile
                } else {
                    Coverage::EntireRevision
                },
                "{path:?} {}",
                r.field_name
            );
            assert_eq!(
                r.revocation,
                Revocation::Unknown,
                "sin red ni DSS no hay información de revocación"
            );
        }
    }
    assert!(total >= 20, "se validaron {total} firmas");
}

#[tokio::test]
async fn detects_tampering_inside_the_signed_range() {
    let mut bytes = std::fs::read(testdata().join("test/out/a4-default[F].pdf")).unwrap();
    let i = bytes.windows(8).position(|w| w == b"Pagina 1").unwrap();
    bytes[i..i + 8].copy_from_slice(b"PAGINA 9");
    let r = &validate::validate(&bytes, &ctx()).await.unwrap()[0];
    assert!(r.structural_valid, "el ByteRange sigue dentro del archivo");
    assert!(!r.intact && !r.valid());
    assert!(
        r.problems.iter().any(|p| p.contains("modificado")),
        "{:?}",
        r.problems
    );
}

#[tokio::test]
async fn untrusted_without_anchor() {
    let bytes = std::fs::read(testdata().join("test/out/fau[F].pdf")).unwrap();
    let r = &validate::validate(
        &bytes,
        &Context {
            anchors: vec![],
            network: None,
            now: 1_800_000_000,
        },
    )
    .await
    .unwrap()[0];
    assert!(
        r.valid() && !r.trusted,
        "válida pero sin cadena de confianza"
    );
    // 1.x only included the signer cert: without a root, the issuer is missing.
    assert!(
        r.problems
            .iter()
            .any(|p| p.contains("emisor") || p.contains("no es de confianza")),
        "{:?}",
        r.problems
    );
}
