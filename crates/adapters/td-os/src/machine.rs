use std::net::UdpSocket;

use td_domain::model::MachineInfo;
use td_domain::ports::MachineInfoProvider;

use crate::platform::{python_machine, python_platform};

/// Datos del equipo, equivalentes a `handlers/machine.py`.
#[derive(Debug, Clone)]
pub struct SystemMachineInfo {
    pub agent_version: String,
    pub websocket_port: u16,
}

impl MachineInfoProvider for SystemMachineInfo {
    fn machine_info(&self) -> MachineInfo {
        MachineInfo {
            hostname: sysinfo::System::host_name().unwrap_or_default(),
            username: username(),
            ip_address: local_ip(),
            mac_address: mac(),
            platform: python_platform().to_string(),
            platform_release: sysinfo::System::kernel_version().unwrap_or_default(),
            platform_version: sysinfo::System::long_os_version().unwrap_or_default(),
            architecture: python_machine().to_string(),
            agent_version: self.agent_version.clone(),
            websocket_port: self.websocket_port,
        }
    }
}

/// Mismo orden de variables que `getpass.getuser()`.
pub fn username() -> String {
    ["LOGNAME", "USER", "LNAME", "USERNAME"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .unwrap_or_default()
}

/// IP de la LAN: "conecta" un socket UDP sin enviar tráfico y lee la dirección local.
pub fn local_ip() -> String {
    UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| {
            s.connect("8.8.8.8:80")?;
            s.local_addr()
        })
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "127.0.0.1".to_string())
}

/// Primera MAC "real" (universal, no multicast, no nula). La 1.x usaba
/// `uuid.getnode()`, que en algunos equipos devuelve un valor aleatorio; aquí
/// se descartan las interfaces virtuales (bit de administración local).
fn mac() -> String {
    let candidates: Vec<[u8; 6]> = mac_address::MacAddressIterator::new()
        .map(|it| it.map(|m| m.bytes()).collect())
        .unwrap_or_default();
    pick_mac(&candidates).map(format_mac).unwrap_or_default()
}

fn pick_mac(candidates: &[[u8; 6]]) -> Option<[u8; 6]> {
    let usable = |m: &&[u8; 6]| m.iter().any(|b| *b != 0) && m[0] & 0x01 == 0;
    candidates
        .iter()
        .filter(usable)
        .find(|m| m[0] & 0x02 == 0)
        .or_else(|| candidates.iter().find(usable))
        .copied()
}

fn format_mac(m: [u8; 6]) -> String {
    m.iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(":")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_universal_mac() {
        let virt = [0x02, 0, 0, 0, 0, 0];
        let real = [0x3c, 0x22, 0xfb, 0x01, 0x02, 0x03];
        let multicast = [0x25, 0x7e, 0x0f, 0xe0, 0xb0, 0x8b];
        assert_eq!(pick_mac(&[virt, multicast, real]), Some(real));
        assert_eq!(pick_mac(&[[0; 6], virt]), Some(virt));
        assert_eq!(pick_mac(&[[0; 6], multicast]), None);
        assert_eq!(format_mac(real), "3c:22:fb:01:02:03");
    }
}
