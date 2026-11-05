//! Firma un PDF con PAdES-B-T (sello de tiempo real) para validarlo con un validador externo.
//! Uso: cargo run -p td-net --example sign_with_tsa -- <tsa_url> <entrada.pdf> <salida.pdf>

use td_net::tsa::HttpTimestamper;
use td_pades::{Appearance, SignatureSpec, SigningTime, sign_pdf};
use td_pkcs12::Pkcs12Signer;

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let signer = Pkcs12Signer::from_pkcs12(
        &std::fs::read(root.join("testdata/pki/fir.p12")).unwrap(),
        "prueba123",
    )
    .unwrap();
    let tsa = HttpTimestamper::new(&args[1]).unwrap();
    let spec = SignatureSpec {
        field_name: "FirmaDigital1".into(),
        page_index: 0,
        rect: [400.0, 760.0, 580.0, 800.0],
        appearance: Appearance::empty(180.0, 40.0),
        reason: "Prueba PAdES-B-T".into(),
        location: "Firma GRA (Rust)".into(),
        contact_info: "otic@regionayacucho.gob.pe".into(),
        time: SigningTime {
            unix: chrono_now(),
            utc_offset_minutes: -300,
        },
    };
    let out = sign_pdf(
        &std::fs::read(&args[2]).unwrap(),
        &spec,
        &signer,
        Some(&tsa),
    )
    .await
    .unwrap();
    std::fs::write(&args[3], out).unwrap();
}

fn chrono_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}
