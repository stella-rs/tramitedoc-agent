//! `stamp_style` over the WebSocket dispatcher: solo_logo, recibido, the firma fallback and invalid values.

mod common;

use base64::Engine;
use serde_json::{Value, json};
use td_ws::Dispatcher;

struct Env {
    d: Dispatcher,
    http: String,
    _agent: common::TestAgent,
}

async fn env() -> Env {
    let agent = common::test_agent();
    let d = Dispatcher::new(
        agent.app.clone(),
        agent.certs.clone(),
        agent.signing.clone(),
        agent.validation.clone(),
    );
    Env {
        d,
        http: common::serve_test_files().await,
        _agent: agent,
    }
}

impl Env {
    async fn sign(&self, extra: Value) -> Value {
        let mut cmd = json!({
            "action": "sign_document", "url": format!("{}/a4-1p.pdf", self.http), "filename": "oficio.pdf",
            "pfx_url": format!("{}/fir.pfx", self.http), "pfx_password": "prueba123", "page_mode": "first",
        });
        cmd.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        serde_json::from_str(&self.d.handle(&cmd.to_string()).await).unwrap()
    }

    fn logo(&self) -> String {
        format!("{}/assets/logo.png", self.http)
    }
}

/// Signature fields (name, rect) of the signed PDF in the response.
fn fields(v: &Value) -> Vec<(String, Vec<f64>)> {
    assert_eq!(v["status"], "success", "{v}");
    let pdf = base64::engine::general_purpose::STANDARD
        .decode(v["data"].as_str().unwrap())
        .unwrap();
    td_application::signatures::list(&pdf)
        .unwrap()
        .into_iter()
        .map(|s| (s.field_name, s.rect))
        .collect()
}

fn height(rect: &[f64]) -> f64 {
    rect[3] - rect[1]
}

#[tokio::test]
async fn solo_logo_is_logo_sized() {
    let e = env().await;
    let f = fields(
        &e.sign(json!({"stamp_style": "solo_logo", "logo_url": e.logo()}))
            .await,
    );
    assert_eq!(f[0].0, "FirmaDigital1");
    assert!((height(&f[0].1) - 40.0).abs() < 0.01, "{f:?}");
    // logo.png is 300x275.
    assert!((f[0].1[2] - f[0].1[0] - 40.0 * 300.0 / 275.0).abs() < 0.01);
}

#[tokio::test]
async fn solo_logo_without_logo_falls_back_to_firma() {
    let e = env().await;
    let firma = fields(&e.sign(json!({})).await);
    let solo = fields(&e.sign(json!({"stamp_style": "solo_logo"})).await);
    assert_eq!(firma[0].1, solo[0].1);
}

#[tokio::test]
async fn recibido_and_explicit_styles() {
    let e = env().await;
    let r = fields(
        &e.sign(
            json!({"stamp_style": "recibido", "logo_url": e.logo(), "cargo": "Mesa de Partes"}),
        )
        .await,
    );
    assert_eq!(r[0].0, "FirmaDigital1");
    assert!(height(&r[0].1) > 50.0, "{r:?}");
    let vb = fields(&e.sign(json!({"stamp_style": "visto_bueno"})).await);
    let legacy_vb = fields(&e.sign(json!({"visto_bueno": true})).await);
    assert_eq!(vb[0].0, "VistoDigital1");
    assert_eq!(vb[0].1, legacy_vb[0].1);
    let firma = fields(
        &e.sign(json!({"stamp_style": "firma", "visto_bueno": true}))
            .await,
    );
    assert_eq!(firma[0].0, "FirmaDigital1");
}

#[tokio::test]
async fn unknown_style_is_rejected() {
    let e = env().await;
    let v = e.sign(json!({"stamp_style": "sello"})).await;
    assert_eq!(v["status"], "error", "{v}");
    assert!(
        v["message"]
            .as_str()
            .unwrap()
            .contains("stamp_style inválido"),
        "{v}"
    );
}

/// `logo_base64` (docs/logo.png, 256x256) wins over `logo_url` and `logo_path` (both non-square).
#[tokio::test]
async fn logo_base64_wins_over_url_and_path() {
    let e = env().await;
    let root = common::repo_root();
    let png = std::fs::read(root.join("docs/logo.png")).unwrap();
    let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
    let vb = root.join("configs/assets/logo-vb.png");
    for logo in [b64.clone(), format!("data:image/png;base64,{b64}")] {
        let f = fields(
            &e.sign(json!({
                "stamp_style": "solo_logo", "logo_base64": logo,
                "logo_url": e.logo(), "logo_path": vb.display().to_string(),
            }))
            .await,
        );
        let r = &f[0].1;
        assert!((height(r) - 40.0).abs() < 0.01, "{f:?}");
        assert!((r[2] - r[0] - 40.0).abs() < 0.01, "logo cuadrado: {f:?}");
    }
}

#[tokio::test]
async fn logo_base64_invalid_or_oversized_is_rejected() {
    let e = env().await;
    let big = base64::engine::general_purpose::STANDARD.encode(vec![0u8; 512 * 1024 + 1]);
    for action in ["sign_document", "sign_membrete_document"] {
        for (logo, msg) in [
            ("no es base64!", "no es un base64 válido"),
            (big.as_str(), "512 KB"),
        ] {
            let v = e
                .sign(json!({"action": action, "logo_base64": logo, "logo_url": e.logo()}))
                .await;
            assert_eq!(v["status"], "error", "{v}");
            assert_eq!(v["error"], "invalid_params", "{v}");
            assert!(v["message"].as_str().unwrap().contains(msg), "{v}");
        }
    }
}

/// The membrete also takes the inline logo.
#[tokio::test]
async fn membrete_accepts_logo_base64() {
    let e = env().await;
    let png = std::fs::read(common::repo_root().join("docs/logo.png")).unwrap();
    let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
    let v = e
        .sign(json!({
            "action": "sign_membrete_document", "logo_base64": b64,
            "lugar_y_fecha": "Lima, 25 de noviembre de 2026", "nombre_doc": "OFICIO N° 001-2026",
        }))
        .await;
    assert_eq!(v["status"], "success", "{v}");
}

/// One revision per page, one logo XObject for all of them (`/TdImageId`).
#[tokio::test]
async fn the_logo_is_embedded_once_for_every_page() {
    let e = env().await;
    let v = e
        .sign(json!({"url": format!("{}/a4-3p.pdf", e.http), "page_mode": "all", "logo_url": e.logo()}))
        .await;
    assert_eq!(fields(&v).len(), 3);
    let pdf = base64::engine::general_purpose::STANDARD
        .decode(v["data"].as_str().unwrap())
        .unwrap();
    let doc = td_pades::PdfDocument::parse(&pdf).unwrap();
    let logos = doc
        .doc
        .objects
        .values()
        .filter(|o| o.as_stream().is_ok_and(|s| s.dict.has(b"TdImageId")))
        .count();
    assert_eq!(logos, 1, "un solo XObject del logo para las tres firmas");
}

#[tokio::test]
async fn logo_label_widens_only_the_firma_stamp() {
    let e = env().await;
    let rect = |v: &Value| fields(v)[0].1.clone();
    let plain = rect(&e.sign(json!({"logo_url": e.logo()})).await);
    let v = e
        .sign(json!({"logo_url": e.logo(), "logo_label": true}))
        .await;
    let label = rect(&v);
    assert!((label[2] - plain[2]).abs() < 0.01, "{label:?} {plain:?}");
    assert!(label[0] < plain[0] - 25.0, "{label:?} {plain:?}");

    let vb = json!({"logo_url": e.logo(), "stamp_style": "visto_bueno"});
    let mut vb_label = vb.clone();
    vb_label["logo_label"] = json!(true);
    assert_eq!(rect(&e.sign(vb).await), rect(&e.sign(vb_label).await));
}
