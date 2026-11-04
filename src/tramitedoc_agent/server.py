"""WebSocket server and command dispatcher.

Mirrors Go's internal/agent/agent.go + websocket.go + commands.go.

Protocol:
  Request:  { "action": "command_name", <flat fields> }
  Response: { "status": "ok|success|error", "action"?: "...", <flat fields> }

The response format matches the Go original exactly so the SGD frontend
receives the same JSON structure.
"""
from __future__ import annotations

import asyncio
import functools
import json
import platform
from concurrent.futures import ThreadPoolExecutor
from typing import Any

import websockets
from websockets.server import WebSocketServerProtocol

from .config import Config
from .logger import get_logger

log = get_logger()

_executor = ThreadPoolExecutor(max_workers=8, thread_name_prefix="tramitedoc")


# ---------------------------------------------------------------------------
# Response builders (mirrors Go's models.Response)
# ---------------------------------------------------------------------------

def _ok(action: str, **fields: Any) -> str:
    resp = {"status": "success", "action": action}
    resp.update({k: v for k, v in fields.items() if v not in (None, "", [], {})})
    return json.dumps(resp, ensure_ascii=False, default=str)


def _error(error_type: str, message: str) -> str:
    return json.dumps(
        {"status": "error", "error": error_type, "message": message},
        ensure_ascii=False,
    )


# ---------------------------------------------------------------------------
# Dispatcher
# ---------------------------------------------------------------------------

async def _dispatch(cfg: Config, raw: str) -> str:
    try:
        cmd = json.loads(raw)
    except json.JSONDecodeError:
        return _error("invalid_json", "Failed to parse command")

    if not isinstance(cmd, dict):
        return _error("invalid_json", "Expected JSON object")

    action = cmd.get("action", "")
    log.info(f"Comando recibido: {action}")

    try:
        return await _route(cfg, action, cmd)
    except Exception as e:
        log.error(f"Error en handler '{action}': {e}")
        return _error("handler_error", str(e))


async def _route(cfg: Config, action: str, cmd: dict) -> str:
    # ------------------------------------------------------------------
    # health_check
    # ------------------------------------------------------------------
    if action == "health_check":
        from .handlers.health import handle_health_check
        from ._version import VERSION
        import platform
        return _ok(
            action,
            version=VERSION,
            platform=platform.system().lower(),
            documents_path=cfg.documents_path,
        )

    # ------------------------------------------------------------------
    # get_machine_info
    # ------------------------------------------------------------------
    if action == "get_machine_info":
        from .handlers.machine import handle_get_machine_info
        result = await handle_get_machine_info(cfg, cmd)
        return _ok(action, **result)

    # ------------------------------------------------------------------
    # list_sign_apps
    # ------------------------------------------------------------------
    if action == "list_sign_apps":
        import dataclasses
        from .launcher.detector import get_sign_apps
        apps = get_sign_apps()
        log.info(f"Encontradas {len(apps)} aplicaciones de firma")
        return _ok(action, sign_apps=[dataclasses.asdict(a) for a in apps])

    # ------------------------------------------------------------------
    # download_and_open
    # ------------------------------------------------------------------
    if action == "download_and_open":
        from .handlers.files import handle_download_and_open
        result = await asyncio.get_event_loop().run_in_executor(
            _executor, functools.partial(_run_async_in_new_loop, handle_download_and_open, cfg, cmd)
        )
        return _ok(action, **result)

    # ------------------------------------------------------------------
    # open_base64_doc
    # ------------------------------------------------------------------
    if action == "open_base64_doc":
        from .handlers.files import handle_open_base64_doc
        result = await asyncio.get_event_loop().run_in_executor(
            _executor, functools.partial(_run_async_in_new_loop, handle_open_base64_doc, cfg, cmd)
        )
        return _ok(action, **result)

    # ------------------------------------------------------------------
    # read_file
    # ------------------------------------------------------------------
    if action == "read_file":
        from .handlers.files import handle_read_file
        result = await asyncio.get_event_loop().run_in_executor(
            _executor, functools.partial(_run_async_in_new_loop, handle_read_file, cfg, cmd)
        )
        return _ok(action, **result)

    # ------------------------------------------------------------------
    # open_folder
    # ------------------------------------------------------------------
    if action == "open_folder":
        from .handlers.folder import handle_open_folder
        result = await asyncio.get_event_loop().run_in_executor(
            _executor, functools.partial(_run_async_in_new_loop, handle_open_folder, cfg, cmd)
        )
        return _ok(action, **result)

    # ------------------------------------------------------------------
    # sign_document
    # ------------------------------------------------------------------
    if action == "sign_document":
        from .handlers.signing import handle_sign_document
        result = await handle_sign_document(cfg, cmd)
        return _ok(action, **result)

    # ------------------------------------------------------------------
    # sign_membrete_document
    # ------------------------------------------------------------------
    if action == "sign_membrete_document":
        from .handlers.signing_membrete import handle_sign_membrete_document
        result = await handle_sign_membrete_document(cfg, cmd)
        return _ok(action, **result)

    # ------------------------------------------------------------------
    # download_to_temp
    # ------------------------------------------------------------------
    if action == "download_to_temp":
        from .handlers.files import handle_download_to_temp
        result = await asyncio.get_event_loop().run_in_executor(
            _executor, functools.partial(_run_async_in_new_loop, handle_download_to_temp, cfg, cmd)
        )
        return _ok(action, **result)

    # ------------------------------------------------------------------
    # list_certificates
    # ------------------------------------------------------------------
    if action == "list_certificates":
        import dataclasses
        from .signature.certificates import list_certificates
        can = cmd.get("can", "")
        certs = await asyncio.get_event_loop().run_in_executor(
            _executor, list_certificates, can, cfg.tsl_url
        )
        # CAN_REQUIRED check (mirrored from Go)
        # (list_certificates raises RuntimeError with "CAN_REQUIRED" message
        #  if V3 card needs CAN — handled in the except above)
        log.info(f"Encontrados {len(certs)} certificados")
        return _ok(
            action,
            certificates=[dataclasses.asdict(c) for c in certs],
            count=len(certs),
        )

    # ------------------------------------------------------------------
    # certificate_details
    # ------------------------------------------------------------------
    if action == "certificate_details":
        cert_id = cmd.get("certificate_id", "")
        if not cert_id:
            return _error("invalid_params", "Certificate ID is required")
        from .signature.certificates import get_certificate_by_id
        cert = await asyncio.get_event_loop().run_in_executor(
            _executor, get_certificate_by_id, cert_id
        )
        details = {
            "subject": cert.subject.rfc4514_string(),
            "issuer": cert.issuer.rfc4514_string(),
            "serial_number": str(cert.serial_number),
            "not_before": cert.not_valid_before_utc.isoformat(),
            "not_after": cert.not_valid_after_utc.isoformat(),
            "signature_algo": cert.signature_hash_algorithm.name if cert.signature_hash_algorithm else "unknown",
        }
        import json as _json
        return _ok(action, message="Certificate details", data=_json.dumps(details))
    
    # ------------------------------------------------------------------
    # convert_to_pdf
    # ------------------------------------------------------------------
    if action == "convert_to_pdf":
        from .handlers.files import handle_convert_to_pdf
        result = await asyncio.get_event_loop().run_in_executor(
            _executor, functools.partial(_run_async_in_new_loop, handle_convert_to_pdf, cfg, cmd)
        )
        return _ok(action, **result)

    # ------------------------------------------------------------------
    # list_document_signatures
    # ------------------------------------------------------------------
    if action == "list_document_signatures":
        from .handlers.signatures import handle_list_document_signatures
        result = await asyncio.get_event_loop().run_in_executor(
            _executor, functools.partial(_run_async_in_new_loop, handle_list_document_signatures, cfg, cmd)
        )
        return _ok(action, **result)

    # ------------------------------------------------------------------
    # validate_document
    # ------------------------------------------------------------------
    if action == "validate_document":
        from .handlers.signatures import handle_validate_document
        result = await asyncio.get_event_loop().run_in_executor(
            _executor, functools.partial(_run_async_in_new_loop, handle_validate_document, cfg, cmd)
        )
        return _ok(action, **result)

    # ------------------------------------------------------------------
    # Unknown
    # ------------------------------------------------------------------
    log.warning(f"Comando no reconocido: {action}")
    return _error("unknown_command", f"Command not recognized: {action}")


def _run_async_in_new_loop(handler_coro_fn, cfg, cmd):
    """Run an async handler in a fresh event loop (used inside ThreadPoolExecutor)."""
    loop = asyncio.new_event_loop()
    try:
        return loop.run_until_complete(handler_coro_fn(cfg, cmd))
    finally:
        loop.close()


# Keep old name for any legacy references
_sync_wrap = _run_async_in_new_loop


# ---------------------------------------------------------------------------
# WebSocket connection handler
# ---------------------------------------------------------------------------

async def _ws_handler(websocket: WebSocketServerProtocol, cfg: Config) -> None:
    addr = websocket.remote_address
    log.info(f"Nueva conexión WebSocket: {addr}")
    try:
        async for message in websocket:
            if not isinstance(message, str):
                continue
            response = await _dispatch(cfg, message)
            await websocket.send(response)
    except websockets.exceptions.ConnectionClosed:
        pass
    finally:
        log.info(f"Conexión cerrada: {addr}")


# ---------------------------------------------------------------------------
# Windows: solo la sesion visible (consola activa) debe mantener el puerto
# ---------------------------------------------------------------------------
# En Windows el agente se relanza para cualquier usuario que inicie sesion,
# haga Cambio Rapido de Usuario o desbloquee la estacion (ver installer.iss).
# Como el puerto TCP es global a la maquina (no aislado por sesion como los
# mutex con nombre), solo puede haber un agente escuchando a la vez: el de
# la sesion actualmente activa. Este watchdog cierra el servidor apenas la
# sesion deja de ser la consola activa (el usuario cambia a otra cuenta),
# liberando el puerto para que el agente de la nueva sesion pueda arrancar.

def _is_console_session_active() -> bool:
    if platform.system() != "Windows":
        return True
    try:
        import ctypes

        kernel32 = ctypes.windll.kernel32
        active_session = kernel32.WTSGetActiveConsoleSessionId()
        if active_session == 0xFFFFFFFF:
            # Sin sesion de consola asignada (estado transitorio): no matar.
            return True
        session_id = ctypes.c_ulong()
        if not kernel32.ProcessIdToSessionId(kernel32.GetCurrentProcessId(), ctypes.byref(session_id)):
            return True
        return session_id.value == active_session
    except Exception:
        return True


async def _session_watchdog(stop_event: asyncio.Event, interval: float = 3.0) -> None:
    if platform.system() != "Windows":
        return
    while not stop_event.is_set():
        await asyncio.sleep(interval)
        if not _is_console_session_active():
            log.info("La sesion ya no es la consola activa (cambio de usuario); liberando el puerto.")
            stop_event.set()
            return


async def _bind_with_retry(handler, port: int, attempts: int = 5, delay: float = 1.5):
    for attempt in range(1, attempts + 1):
        try:
            return await websockets.serve(handler, "0.0.0.0", port, max_size=20 * 1024 * 1024)
        except OSError:
            if attempt == attempts:
                raise
            log.warning(
                f"Puerto {port} en uso (posible sesion anterior aun liberandolo), "
                f"reintentando {attempt}/{attempts}..."
            )
            await asyncio.sleep(delay)


# ---------------------------------------------------------------------------
# Server startup
# ---------------------------------------------------------------------------

async def serve(cfg: Config) -> None:
    import functools
    handler = functools.partial(_ws_handler, cfg=cfg)

    ws_server = await _bind_with_retry(handler, cfg.websocket_port)
    log.info(f"Servidor WebSocket escuchando en el puerto {cfg.websocket_port}")

    stop_event = asyncio.Event()
    watchdog_task = asyncio.create_task(_session_watchdog(stop_event))
    try:
        await stop_event.wait()
    finally:
        watchdog_task.cancel()
        ws_server.close()
        await ws_server.wait_closed()
