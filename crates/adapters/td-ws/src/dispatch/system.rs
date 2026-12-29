//! System handlers: agent health, machine info and installed signing apps.

use serde_json::{Map, Value, json};
use tracing::info;

use super::guard::remote;
use super::{Dispatcher, obj};

impl Dispatcher {
    pub(super) async fn health_check(&self, origin: Option<&str>) -> Map<String, Value> {
        let info = self.app.agent_info();
        // The path has the user's name: a page without permission gets it empty.
        let known = match (&self.sites, remote(origin)) {
            (Some(gate), Some(site)) => gate.allowed(site).await,
            _ => true,
        };
        let documents_path = if known {
            info.documents_path.display().to_string()
        } else {
            String::new()
        };
        obj(json!({
            "version": info.version,
            "platform": info.platform,
            "documents_path": documents_path,
        }))
    }

    pub(super) fn machine_info(&self) -> Map<String, Value> {
        let m = self.app.machine_info();
        info!(
            "get_machine_info: hostname={:?} ip={:?} user={:?}",
            m.hostname, m.ip_address, m.username
        );
        obj(json!({
            "hostname": m.hostname,
            "username": m.username,
            "ip_address": m.ip_address,
            "mac_address": m.mac_address,
            "platform": m.platform,
            "platform_release": m.platform_release,
            "platform_version": m.platform_version,
            "architecture": m.architecture,
            "agent_version": m.agent_version,
            "websocket_port": m.websocket_port,
        }))
    }

    pub(super) fn list_sign_apps(&self) -> Map<String, Value> {
        let apps: Vec<Value> = self
            .app
            .list_sign_apps()
            .into_iter()
            .map(|a| json!({"id": a.id, "name": a.name, "path": a.path, "version": a.version, "is_default": a.is_default}))
            .collect();
        obj(json!({ "sign_apps": apps }))
    }
}
