"""get_machine_info handler. Returns identifying info about the host machine."""
from __future__ import annotations

import getpass
import platform
import socket
import uuid

from ..config import Config
from .._version import VERSION
from ..logger import get_logger

log = get_logger()


def _local_ip() -> str:
    """Best-effort LAN IP: opens a UDP socket to a public address without sending traffic."""
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    try:
        s.connect(("8.8.8.8", 80))
        return s.getsockname()[0]
    except OSError:
        return "127.0.0.1"
    finally:
        s.close()


def _mac_address() -> str:
    node = uuid.getnode()
    return ":".join(f"{(node >> ele) & 0xFF:02x}" for ele in range(40, -8, -8))


async def handle_get_machine_info(cfg: Config, _payload: dict) -> dict:
    hostname = socket.gethostname()
    try:
        username = getpass.getuser()
    except Exception:
        username = ""

    info = {
        "hostname": hostname,
        "username": username,
        "ip_address": _local_ip(),
        "mac_address": _mac_address(),
        "platform": platform.system().lower(),
        "platform_release": platform.release(),
        "platform_version": platform.version(),
        "architecture": platform.machine(),
        "agent_version": VERSION,
        "websocket_port": cfg.websocket_port,
    }
    log.info(f"get_machine_info: hostname={hostname!r} ip={info['ip_address']!r} user={username!r}")
    return info
