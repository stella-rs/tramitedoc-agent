//! Signing timings (release build, ignored):
//! `cargo test --release -p tramitedoc-agent --test perf -- --ignored --nocapture`.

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
        pfx_content: Some(read("testdata/test/pki/fir.p12")),
        pfx_password: "prueba123".into(),
        logo_content: Some(read("configs/assets/logo.png")),
        cargo: "Jefe de Oficina".into(),
        page_mode: page_mode.into(),
        lugar_y_fecha: "Lima, 25 de noviembre de 2026".into(),
        nombre_doc: "OFICIO N° 001-2026".into(),
        ..Default::default()
    }
}

async fn time<T, F: Future<Output = T>>(label: &str, runs: u32, f: impl Fn() -> F) {
    f().await;
    let start = Instant::now();
    for _ in 0..runs {
        f().await;
    }
    println!(
        "{label:<46} {:>9.2} ms",
        start.elapsed().as_secs_f64() * 1000.0 / runs as f64
    );
}

fn pages(pdf: &[u8]) -> usize {
    td_pades::PdfDocument::parse(pdf).unwrap().page_count()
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
    let one = read("testdata/pdf/a4-1p.pdf");
    let three = read("testdata/pdf/a4-3p.pdf");
    let multi = read("testdata/pdf/sgd-memorandum-multiple.pdf");
    let sign =
        |o: SignOptions, kind: SignKind| async move { uc.sign(kind, &o).await.unwrap().bytes };
    // A document that already went through several signers (12 revisions).
    let mut signed = three.clone();
    for _ in 0..4 {
        signed = sign(opts(signed, "all"), SignKind::Document).await;
    }

    time("a4 1 página, firma con logo", 50, || {
        sign(opts(one.clone(), "first"), SignKind::Document)
    })
    .await;
    time("a4 1 página, firma sin logo", 50, || {
        let mut o = opts(one.clone(), "first");
        o.logo_content = None;
        sign(o, SignKind::Document)
    })
    .await;
    time("membrete", 50, || {
        sign(opts(one.clone(), "first"), SignKind::Membrete)
    })
    .await;
    time("a4 3 páginas, firma en todas", 20, || {
        sign(opts(three.clone(), "all"), SignKind::Document)
    })
    .await;
    let label = format!("sgd-memorandum-multiple ({} p.), todas", pages(&multi));
    time(&label, 10, || {
        sign(opts(multi.clone(), "all"), SignKind::Document)
    })
    .await;
    time("PDF con 12 revisiones, 1 firma más", 20, || {
        sign(opts(signed.clone(), "first"), SignKind::Document)
    })
    .await;
    time("lote de 20 x a4 3 páginas, todas", 3, || async {
        for _ in 0..20 {
            sign(opts(three.clone(), "all"), SignKind::Document).await;
        }
    })
    .await;
}
