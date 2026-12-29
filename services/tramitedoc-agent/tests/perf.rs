//! Signing and validation times, each with a maximum (release build, ignored): `make test-perf`.
//!
//! The limits are about ten times what a laptop takes, so a slow CI machine passes and a change of
//! order of magnitude (reading the PDF once per page, for example) does not.

mod common;

use std::future::Future;
use std::time::Instant;

use td_application::{SignKind, SignOptions, SigningUseCases, Storage};

fn read(path: &str) -> Vec<u8> {
    std::fs::read(common::repo_root().join(path)).unwrap()
}

fn opts(document: Vec<u8>, page_mode: &str) -> SignOptions {
    SignOptions {
        filename: "oficio.pdf".into(),
        content: Some(document),
        pfx_content: Some(read("test/pki/fir.p12")),
        pfx_password: "prueba123".into(),
        logo_content: Some(read("configs/assets/logo.png")),
        cargo: "Jefe de Oficina".into(),
        page_mode: page_mode.into(),
        lugar_y_fecha: "Lima, 25 de noviembre de 2026".into(),
        nombre_doc: "OFICIO N° 001-2026".into(),
        ..Default::default()
    }
}

/// Times of one run: printed as a Markdown table, and every row has a maximum.
#[derive(Default)]
struct Report {
    slow: Vec<String>,
}

impl Report {
    /// Mean of `runs` (after one warm-up); above `max_ms` the test fails.
    async fn time<T, F: Future<Output = T>>(
        &mut self,
        label: &str,
        max_ms: f64,
        runs: u32,
        f: impl Fn() -> F,
    ) -> f64 {
        f().await;
        let start = Instant::now();
        for _ in 0..runs {
            f().await;
        }
        let ms = start.elapsed().as_secs_f64() * 1000.0 / runs as f64;
        println!("| {label:<44} | {ms:>9.2} | {max_ms:>9.0} |");
        if ms > max_ms {
            self.slow
                .push(format!("{label}: {ms:.1} ms (máximo {max_ms})"));
        }
        ms
    }
}

fn pages(pdf: &[u8]) -> usize {
    td_pades::PdfDocument::parse(pdf).unwrap().page_count()
}

/// A scanned file: `pages` A4 pages with an incompressible image of `kb` KB each.
fn scanned(pages: u32, kb: usize) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    let mut seed = 0x9e37_79b9_u32;
    let kids: String = (0..pages).map(|i| format!("{} 0 R ", 3 + i * 2)).collect();
    let mut object = |out: &mut Vec<u8>, body: &[u8]| {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    object(&mut out, b"<</Type/Catalog/Pages 2 0 R>>");
    object(
        &mut out,
        format!("<</Type/Pages/Count {pages}/Kids[{kids}]/MediaBox[0 0 595 842]>>").as_bytes(),
    );
    for i in 0..pages {
        let image = 4 + i * 2;
        object(
            &mut out,
            format!("<</Type/Page/Parent 2 0 R/Resources<</XObject<</Im0 {image} 0 R>>>>>>")
                .as_bytes(),
        );
        let mut body = format!(
            "<</Type/XObject/Subtype/Image/Width 1024/Height {kb}/ColorSpace/DeviceGray/BitsPerComponent 8/Length {}>>\nstream\n",
            kb * 1024
        )
        .into_bytes();
        body.extend((0..kb * 1024).map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        }));
        body.extend_from_slice(b"\nendstream");
        object(&mut out, &body);
    }
    let xref = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes(),
    );
    for o in &offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{xref}\n%%EOF\n",
            offsets.len() + 1
        )
        .as_bytes(),
    );
    out
}

#[tokio::test]
#[ignore]
async fn timings() {
    let agent = common::test_agent();
    let uc = SigningUseCases {
        config: td_application::SigningConfig {
            storage: Storage::Memory,
            ..agent.signing.config.clone()
        },
        ..agent.signing.clone()
    };
    let uc = &uc;
    let one = read("test/pdf/a4-1p.pdf");
    let three = read("test/pdf/a4-3p.pdf");
    let multi = read("test/pdf/sgd-memorandum-multiple.pdf");
    let sign =
        |o: SignOptions, kind: SignKind| async move { uc.sign(kind, &o).await.unwrap().bytes };
    // A document that already went through several signers (12 revisions).
    let mut signed = three.clone();
    for _ in 0..4 {
        signed = sign(opts(signed, "all"), SignKind::Document).await;
    }

    let mut report = Report::default();
    println!("| Caso | ms | máximo |\n| --- | ---: | ---: |");
    report
        .time("a4 1 página, firma con logo", 60.0, 50, || {
            sign(opts(one.clone(), "first"), SignKind::Document)
        })
        .await;
    report
        .time("a4 1 página, firma sin logo", 60.0, 50, || {
            let mut o = opts(one.clone(), "first");
            o.logo_content = None;
            sign(o, SignKind::Document)
        })
        .await;
    report
        .time("membrete", 60.0, 50, || {
            sign(opts(one.clone(), "first"), SignKind::Membrete)
        })
        .await;
    report
        .time("a4 3 páginas, firma en todas", 90.0, 20, || {
            sign(opts(three.clone(), "all"), SignKind::Document)
        })
        .await;
    let label = format!("sgd-memorandum-multiple ({} p.), todas", pages(&multi));
    report
        .time(&label, 90.0, 10, || {
            sign(opts(multi.clone(), "all"), SignKind::Document)
        })
        .await;
    report
        .time("PDF con 12 revisiones, 1 firma más", 80.0, 20, || {
            sign(opts(signed.clone(), "first"), SignKind::Document)
        })
        .await;
    let big = scanned(40, 512);
    let one_page = report
        .time("escaneado 40 p. y 20 MB, firma en una", 300.0, 3, || {
            sign(opts(big.clone(), "first"), SignKind::Document)
        })
        .await;
    let all_pages = report
        .time("escaneado 40 p. y 20 MB, firma en todas", 900.0, 3, || {
            sign(opts(big.clone(), "all"), SignKind::Document)
        })
        .await;
    let big = sign(opts(big, "all"), SignKind::Document).await;
    report
        .time("escaneado con 40 firmas, validarlas", 400.0, 2, || async {
            let found = agent.validation.validate_bytes(&big).await.unwrap();
            assert_eq!(found.len(), 40);
        })
        .await;
    report
        .time("lote de 20 x a4 3 páginas, todas", 1800.0, 3, || async {
            for _ in 0..20 {
                sign(opts(three.clone(), "all"), SignKind::Document).await;
            }
        })
        .await;
    // Independent of the machine: 40 signatures must not cost 40 readings of the file.
    let ratio = all_pages / one_page;
    println!("\nFirmar las 40 páginas cuesta {ratio:.1} veces lo que firmar una (máximo 15).");
    if ratio > 15.0 {
        report
            .slow
            .push(format!("40 páginas / 1 página = {ratio:.1}"));
    }
    assert!(
        report.slow.is_empty(),
        "más lento de lo permitido: {:#?}",
        report.slow
    );
}
