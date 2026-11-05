//! System handlers: agent health, machine info and installed signing apps.

use serde_json::{Map, Value, json};
use tracing::info;

use super::{Dispatcher, obj};

impl Dispatcher {
    pub(super) fn health_check(&self) -> Map<String, Value> {
        let info = self.app.agent_info();
        obj(json!({
            "version": info.version,
            "platform": info.platform,
            "documents_path": info.documents_path.display().to_string(),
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
