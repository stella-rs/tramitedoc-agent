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
        http: common::serve_testdata().await,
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
