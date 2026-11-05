//! Firma cada PDF de testdata/pdf/source/ dos veces (fir y luego ec256) para
//! validarlos con un validador externo (Adobe Acrobat, FirmaPerú).
//!
//! Uso: cargo run -p td-pades --example sign_corpus -- <carpeta de salida>

use std::path::PathBuf;

use td_pades::{Appearance, SignatureSpec, SigningTime, StandardFont, sign_pdf};
use td_pkcs12::Pkcs12Signer;

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let out_dir = PathBuf::from(std::env::args().nth(1).expect("carpeta de salida"));
    std::fs::create_dir_all(&out_dir).unwrap();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let p12 = |n: &str| {
        Pkcs12Signer::from_pkcs12(
            &std::fs::read(root.join("testdata/pki").join(n)).unwrap(),
            "prueba123",
        )
        .unwrap()
    };
    let signers = [
        (
            "FirmaDigital1",
            p12("fir.p12"),
            [400.0, 760.0, 580.0, 800.0],
        ),
        ("VistoDigital1", p12("ec256.p12"), [10.0, 60.0, 90.0, 120.0]),
    ];

    let mut entries: Vec<_> = std::fs::read_dir(root.join("testdata/pdf/source"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for src in entries {
        let name = src.file_name().unwrap().to_string_lossy().into_owned();
        let mut pdf = std::fs::read(&src).unwrap();
        let mut failed = None;
        for (field, signer, rect) in &signers {
            let w = rect[2] - rect[0];
            let h = rect[3] - rect[1];
            let content = format!(
                "q 0.2 0.4 0.8 RG 0.5 w 0 0 {w} {h} re S Q BT /F1 6 Tf 2 {} Td (Firmado por Rust - Señal) Tj ET",
                h - 8.0
            );
            let appearance = Appearance {
                width: w,
                height: h,
                content: content.chars().map(|c| c as u32 as u8).collect(),
                fonts: vec![StandardFont {
                    resource: "F1".into(),
                    base_font: "Helvetica".into(),
                }],
                images: vec![],
            };
            let spec = SignatureSpec {
                field_name: field.to_string(),
                page_index: 0,
                rect: *rect,
                appearance,
                reason: "Soy el autor del documento".into(),
                location: "Firma GRA (Rust), PKCS12".into(),
                contact_info: "otic@regionayacucho.gob.pe".into(),
                time: SigningTime {
                    unix: 1_778_100_837,
                    utc_offset_minutes: -300,
                },
            };
            match sign_pdf(&pdf, &spec, signer, None).await {
                Ok(signed) => pdf = signed,
                Err(e) => {
                    failed = Some(e.to_string());
                    break;
                }
            }
        }
        match failed {
            None => {
                std::fs::write(out_dir.join(&name), &pdf).unwrap();
                println!("firmado  {name}");
            }
            Some(e) => println!("error    {name}: {e}"),
        }
    }
}
