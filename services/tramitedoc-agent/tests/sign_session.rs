//! `sign_session` over WebSocket: a fake tramitedoc-api session signed with a simulated DNIe (`fir.p12`, DNI 12345678).

mod common;

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use td_application::SessionSigning;
use td_domain::model::{CertificateDer, CertificateInfo, SessionDocument, SessionPlacement};
use td_domain::ports::{BoxFuture, CertificateStore, Pkcs12Opener, SignSessionClient, Signer};
use td_domain::{DomainError, Result};
use td_ws::Dispatcher;

const API: &str = "https://firma-api.test";

/// DNIe stand-in: the id `dnie-fir` signs with the test PKI's `fir.p12`.
struct FakeDnie;

impl CertificateStore for FakeDnie {
    fn name(&self) -> &'static str {
        "DNIe (prueba)"
    }
    fn list<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Vec<CertificateInfo>>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn find<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Option<CertificateDer>>> {
        Box::pin(async { Ok(None) })
    }
    fn signer<'a>(
        &'a self,
        id: &'a str,
        _pin: &'a str,
    ) -> BoxFuture<'a, Result<Option<Box<dyn Signer>>>> {
        Box::pin(async move {
            if id != "dnie-fir" {
                return Ok(None);
            }
            let p12 = std::fs::read(common::repo_root().join("test/test/pki/fir.p12")).unwrap();
            td_pkcs12::Pkcs12Files.open(&p12, "prueba123").map(Some)
        })
    }
}

/// The API side: one session for `dni`, records the PDF handed back.
struct FakeApi {
    dni: String,
    /// `stamp_style` and inline logo of the session options.
    style: (String, Option<Vec<u8>>),
    /// Protocol 2 additions to the session (letterhead, several positions).
    tweak: fn(&mut SessionDocument),
    received: Mutex<Option<Vec<u8>>>,
}

impl SignSessionClient for FakeApi {
    fn fetch<'a>(
        &'a self,
        api_url: &'a str,
        id: &'a str,
        ticket: &'a str,
    ) -> BoxFuture<'a, Result<SessionDocument>> {
        Box::pin(async move {
            assert_eq!((api_url, id), (API, "s-1"));
            if ticket != "tds_ok" {
                return Err(DomainError::unauthenticated("Ticket de firma inválido"));
            }
            let pdf = std::fs::read(common::repo_root().join("test/pdf/a4-3p.pdf")).unwrap();
            let mut doc = SessionDocument {
                session_id: id.into(),
                filename: "a4-3p.pdf".into(),
                expected_dni: self.dni.clone(),
                signer_name: "Juan Prueba".into(),
                content: pdf,
                motivo: "Aprobación".into(),
                page_mode: "first".into(),
                stamp_style: self.style.0.clone(),
                logo_content: self.style.1.clone(),
                ..Default::default()
            };
            (self.tweak)(&mut doc);
            Ok(doc)
        })
    }
    fn complete<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        signed: &'a [u8],
    ) -> BoxFuture<'a, Result<String>> {
        *self.received.lock().unwrap() = Some(signed.to_vec());
        Box::pin(async { Ok("signed".to_string()) })
    }
}

fn dispatcher(dni: &str, trusted: &[&str]) -> (Dispatcher, Arc<FakeApi>, common::TestAgent) {
    dispatcher_with(dni, trusted, (String::new(), None))
}

fn dispatcher_with(
    dni: &str,
    trusted: &[&str],
    style: (String, Option<Vec<u8>>),
) -> (Dispatcher, Arc<FakeApi>, common::TestAgent) {
    dispatcher_full(dni, trusted, style, |_| {})
}

fn dispatcher_full(
    dni: &str,
    trusted: &[&str],
    style: (String, Option<Vec<u8>>),
    tweak: fn(&mut SessionDocument),
) -> (Dispatcher, Arc<FakeApi>, common::TestAgent) {
    let agent = common::test_agent_with_stores(vec![Arc::new(FakeDnie)]);
    let api = Arc::new(FakeApi {
        dni: dni.into(),
        style,
        tweak,
        received: Mutex::new(None),
    });
    let d = Dispatcher::new(
        agent.app.clone(),
        agent.certs.clone(),
        agent.signing.clone(),
        agent.validation.clone(),
    )
    .with_sessions(SessionSigning {
        signing: agent.signing.clone(),
        client: api.clone(),
        trusted_apis: trusted.iter().map(|s| s.to_string()).collect(),
        confirmer: None,
    });
    (d, api, agent)
}

async fn sign(d: &Dispatcher, api_url: &str, ticket: &str) -> Value {
    let cmd = json!({
        "action": "sign_session", "api_url": api_url, "session_id": "s-1",
        "ticket": ticket, "certificate_id": "dnie-fir", "pin": "123456",
    });
    serde_json::from_str(&d.handle(&cmd.to_string()).await).unwrap()
}

#[tokio::test]
async fn own_dnie_signs_and_hands_back_the_pdf() {
    let (d, api, _agent) = dispatcher("12345678", &[API]);
    let v = sign(&d, &format!("{API}/"), "tds_ok").await;
    assert_eq!(
        (v["status"].as_str(), v["session_status"].as_str()),
        (Some("success"), Some("signed")),
        "{v}"
    );
    assert_eq!(v["pages_stamped"], 1);
    let pdf = api.received.lock().unwrap().clone().unwrap();
    let list = td_application::signatures::list(&pdf).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].dni, "12345678");
}

#[tokio::test]
async fn dnie_of_another_person_is_refused_before_signing() {
    let (d, api, _agent) = dispatcher("87654321", &[API]);
    let v = sign(&d, API, "tds_ok").await;
    assert_eq!(v["status"], "error", "{v}");
    assert!(
        v["message"].as_str().unwrap().contains("DNI 12345678"),
        "{v}"
    );
    assert!(api.received.lock().unwrap().is_none());
}

#[tokio::test]
async fn only_trusted_apis_and_valid_tickets() {
    let (d, _, _agent) = dispatcher("12345678", &[API]);
    let v = sign(&d, "https://otra-api.test", "tds_ok").await;
    assert!(
        v["message"]
            .as_str()
            .unwrap()
            .contains("no está entre las de confianza"),
        "{v}"
    );
    let v = sign(&d, API, "tds_malo").await;
    assert!(v["message"].as_str().unwrap().contains("Ticket"), "{v}");
    let (d, _, _agent) = dispatcher("12345678", &[]);
    let v = sign(&d, API, "tds_ok").await;
    assert!(
        v["message"].as_str().unwrap().contains("trusted_apis"),
        "{v}"
    );
}

#[tokio::test]
async fn session_stamp_style_and_inline_logo() {
    let logo = std::fs::read(common::repo_root().join("configs/assets/logo.png")).unwrap();
    let (d, api, _agent) = dispatcher_with("12345678", &[API], ("solo_logo".into(), Some(logo)));
    let v = sign(&d, API, "tds_ok").await;
    assert_eq!(v["status"], "success", "{v}");
    let pdf = api.received.lock().unwrap().clone().unwrap();
    let rect = td_application::signatures::list(&pdf).unwrap()[0]
        .rect
        .clone();
    assert!((rect[3] - rect[1] - 40.0).abs() < 0.01, "{rect:?}");
}

#[tokio::test]
async fn letterhead_session_signs_page_one_with_the_letterhead() {
    let (d, api, _agent) = dispatcher_full("12345678", &[API], (String::new(), None), |doc| {
        doc.membrete = true;
        doc.lugar_y_fecha = "Ayacucho, 21 de diciembre del 2026".into();
        doc.nombre_doc = "OFICIO N° 000123-2026-GRA/GG".into();
    });
    let v = sign(&d, API, "tds_ok").await;
    assert_eq!(v["status"], "success", "{v}");
    let pdf = api.received.lock().unwrap().clone().unwrap();
    let list = td_application::signatures::list(&pdf).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!((list[0].dni.as_str(), list[0].valid), ("12345678", true));
}

#[tokio::test]
async fn several_positions_are_signed_in_turn_and_handed_back_once() {
    let (d, api, _agent) = dispatcher_full("12345678", &[API], (String::new(), None), |doc| {
        doc.placements = vec![
            SessionPlacement {
                page_mode: "list".into(),
                pages: vec![1, 2],
                stamp_x: 0.05,
                stamp_y: 0.8,
            },
            SessionPlacement {
                page_mode: "last".into(),
                pages: vec![],
                stamp_x: 0.6,
                stamp_y: 0.1,
            },
        ];
    });
    let v = sign(&d, API, "tds_ok").await;
    assert_eq!(v["status"], "success", "{v}");
    assert_eq!(v["pages_stamped"], 3);
    let pdf = api.received.lock().unwrap().clone().unwrap();
    // Two on the left (pages 1 and 2), one at 0.6 of the width (last page); all from the session's DNI.
    let list = td_application::signatures::list(&pdf).unwrap();
    assert_eq!(list.len(), 3);
    assert!(list.iter().all(|s| s.dni == "12345678" && s.valid));
    let left = list.iter().filter(|s| s.rect[0] < 100.0).count();
    let right = list.iter().filter(|s| s.rect[0] > 300.0).count();
    assert_eq!(
        (left, right),
        (2, 1),
        "{:?}",
        list.iter().map(|s| &s.rect).collect::<Vec<_>>()
    );
}
