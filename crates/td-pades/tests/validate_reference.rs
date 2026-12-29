//! The Rust validator against the committed reference (test/out, signed by 2.x with the test PKI).

use std::path::PathBuf;

use td_pades::validate::{self, Context, Coverage, Revocation};
use td_x509::ParsedCert;

fn test_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test")
}

fn root() -> ParsedCert {
    use base64::Engine;
    let pem = std::fs::read_to_string(test_dir().join("pki/root-ca.pem")).unwrap();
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
    for entry in std::fs::read_dir(test_dir().join("out")).unwrap().flatten() {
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
    let mut bytes = std::fs::read(test_dir().join("out/a4-default[F].pdf")).unwrap();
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
    let bytes = std::fs::read(test_dir().join("out/fau[F].pdf")).unwrap();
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

/// The `ByteRange` comes from the PDF: whatever it says, the answer is "not valid", never a crash.
#[tokio::test]
async fn hostile_byte_ranges_are_only_invalid() {
    let good = std::fs::read(test_dir().join("out/a4-default[F].pdf")).unwrap();
    let open = b"/ByteRange [";
    let at = good.windows(open.len()).position(|w| w == open).unwrap() + open.len() - 1;
    let width = good[at..].iter().position(|b| *b == b']').unwrap() + 1;
    for range in [
        "[0 999999999 0 10",
        "[0 10 999999999 10",
        "[0 10 20 9223372036854775807",
        "[0 10 9223372036854775807 1",
        "[0 500 20 100",
        "[0 -1 20 100",
        "[0 10 20",
        "[",
    ] {
        let mut bytes = good.clone();
        let hostile = format!("{range:<0$}]", width - 1);
        // Numbers longer than the slot take the spaces that follow it.
        assert!(hostile.len() <= width + 4, "{range}");
        bytes.splice(at..at + width, hostile.bytes());
        let Ok(found) = validate::validate(&bytes, &ctx()).await else {
            continue;
        };
        assert!(found.iter().all(|r| !r.valid()), "{range}");
    }
}
