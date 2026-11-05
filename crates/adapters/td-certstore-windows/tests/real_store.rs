//! Almacén MY real. Requiere `TD_WINDOWS_STORE_TEST=1` y que el CI haya
//! importado `fir-legacy.p12` y `ec256-legacy.p12` en `Cert:\CurrentUser\My`.
#![cfg(windows)]

use std::sync::Arc;

use p256::pkcs8::DecodePublicKey as _;
use rsa::pkcs8::DecodePublicKey;
use sha2::Digest;
use td_certstore_windows::WindowsStore;
use td_domain::model::{DigestAlgorithm, TrustedIssuers};
use td_domain::ports::{BoxFuture, CertificateStore, Clock, TrustList};

struct Now;
impl Clock for Now {
    fn now_unix(&self) -> i64 {
        1_800_000_000
    }
    fn current_year(&self) -> i32 {
        2027
    }
}

/// TSL no disponible: fail-open.
struct NoTsl;
impl TrustList for NoTsl {
    fn trusted_issuers(&self) -> BoxFuture<'_, Arc<TrustedIssuers>> {
        Box::pin(async { Arc::new(TrustedIssuers::default()) })
    }
}

#[tokio::test]
async fn lists_and_signs_with_the_my_store() {
    if std::env::var("TD_WINDOWS_STORE_TEST").is_err() {
        eprintln!("omitido: definir TD_WINDOWS_STORE_TEST=1 (el CI importa la PKI de prueba)");
        return;
    }
    let store = WindowsStore::new(Arc::new(NoTsl), Arc::new(Now));
    let certs = store.list("").await.unwrap();
    let fir = certs
        .iter()
        .find(|c| c.id == "12345678-1001")
        .expect("fir en el almacén MY");
    assert_eq!(
        (fir.source.as_str(), fir.dni.as_str()),
        ("windows-capi-my-store", "12345678")
    );
    let ec = certs
        .iter()
        .find(|c| c.dni == "55667788")
        .expect("ec256 en el almacén MY");

    let digest = sha2::Sha256::digest(b"atributos firmados");
    for cert in [fir, ec] {
        let parsed = td_x509::ParsedCert::from_der(&cert.der.0).unwrap();
        let signer = store.signer(&cert.id, "").await.unwrap().unwrap();
        let sig = signer
            .sign_digest(DigestAlgorithm::Sha256, &digest)
            .await
            .unwrap();
        if parsed.key_kind() == td_x509::cert::KeyKind::Rsa {
            rsa::RsaPublicKey::from_public_key_der(&parsed.spki_der())
                .unwrap()
                .verify(rsa::Pkcs1v15Sign::new::<sha2::Sha256>(), &digest, &sig)
                .expect("RSA");
        } else {
            use p256::ecdsa::signature::hazmat::PrehashVerifier;
            let vk = p256::ecdsa::VerifyingKey::from_public_key_der(&parsed.spki_der()).unwrap();
            vk.verify_prehash(
                &digest,
                &p256::ecdsa::Signature::from_der(&sig).expect("DER"),
            )
            .expect("ECDSA");
        }
    }

    // Búsqueda por número de serie y por CN, como el agente Python.
    assert!(store.find("1001").await.unwrap().is_some());
    assert!(
        store
            .find("PRUEBA PEREZ JUAN CARLOS FIR 12345678 hard")
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(
        store.find("NOPE").await.unwrap_err().to_string(),
        "'Certificado no encontrado: NOPE'"
    );
}
