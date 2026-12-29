//! Permission per web page: nothing but `health_check` answers until the user allows the page.

mod common;

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use td_domain::Result;
use td_domain::ports::{BoxFuture, SitePermissions};
use td_ws::Dispatcher;

const SGD: Option<&str> = Some("https://sgd.example");
const OTHER: Option<&str> = Some("https://otra.example");

/// The user allows only the SGD; keeps the answers in memory.
#[derive(Default)]
struct OnlySgd {
    asked: Mutex<Vec<String>>,
    saved: Mutex<Vec<String>>,
}

impl SitePermissions for OnlySgd {
    fn is_allowed<'a>(&'a self, site: &'a str) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move { Ok(self.saved.lock().unwrap().iter().any(|s| s == site)) })
    }
    fn ask<'a>(&'a self, site: &'a str) -> BoxFuture<'a, Result<bool>> {
        self.asked.lock().unwrap().push(site.into());
        Box::pin(async move { Ok(Some(site) == SGD) })
    }
    fn allow<'a>(&'a self, site: &'a str) -> BoxFuture<'a, Result<()>> {
        self.saved.lock().unwrap().push(site.into());
        Box::pin(async { Ok(()) })
    }
}

fn dispatcher(agent: &common::TestAgent, sites: Arc<OnlySgd>) -> Dispatcher {
    Dispatcher::new(
        agent.app.clone(),
        agent.certs.clone(),
        agent.signing.clone(),
        agent.validation.clone(),
    )
    .with_sites(sites)
}

async fn send(d: &Dispatcher, origin: Option<&str>, cmd: Value) -> Value {
    serde_json::from_str(&d.handle_from(origin, &cmd.to_string()).await).unwrap()
}

#[tokio::test]
async fn a_page_gets_nothing_until_the_user_allows_it() {
    let agent = common::test_agent();
    let sites = Arc::new(OnlySgd::default());
    let d = dispatcher(&agent, sites.clone());

    // The page may know there is an agent, not who uses the PC.
    let v = send(&d, OTHER, json!({"action": "health_check"})).await;
    assert_eq!(v["status"], "success", "{v}");
    assert!(v.get("documents_path").is_none(), "{v}");
    assert!(sites.asked.lock().unwrap().is_empty(), "no pregunta");

    for action in [
        "get_machine_info",
        "list_certificates",
        "certificate_details",
        "read_file",
        "convert_to_pdf",
        "download_to_temp",
        "download_and_open",
        "open_base64_doc",
        "open_folder",
        "list_sign_apps",
        "list_document_signatures",
        "validate_document",
        "sign_document",
        "sign_membrete_document",
        "sign_session",
    ] {
        let v = send(&d, OTHER, json!({ "action": action })).await;
        assert_eq!(v["error"], "site_not_allowed", "{action}: {v}");
    }
    assert_eq!(sites.asked.lock().unwrap().len(), 1, "una sola pregunta");

    let v = send(&d, SGD, json!({"action": "get_machine_info"})).await;
    assert_eq!(v["status"], "success", "{v}");
    let v = send(&d, SGD, json!({"action": "health_check"})).await;
    assert!(v["documents_path"].is_string(), "{v}");
    assert_eq!(sites.asked.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn local_apps_do_not_need_permission() {
    let agent = common::test_agent();
    let sites = Arc::new(OnlySgd::default());
    let d = dispatcher(&agent, sites.clone());
    for origin in [
        None,
        Some("tauri://localhost"),
        Some("http://localhost:3000"),
    ] {
        let v = send(&d, origin, json!({"action": "get_machine_info"})).await;
        assert_eq!(v["status"], "success", "{origin:?}: {v}");
    }
    let v = send(&d, Some("null"), json!({"action": "get_machine_info"})).await;
    assert_eq!(v["error"], "site_not_allowed", "{v}");
    assert!(sites.asked.lock().unwrap().is_empty());
}
