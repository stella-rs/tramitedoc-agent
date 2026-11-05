"""Congela el contrato REST del modo servidor del agente Python (`tramitedoc-agent api`).

Ejecuta la app FastAPI REAL (`tramitedoc_agent.api.app.create_app`) contra un
PostgreSQL de verdad (contenedor efímero, o `--database-url`), con:
  - un servidor HTTP local que sirve los PDFs de prueba y los PFX;
  - el JWT de Zitadel simulado (`auth._validate_jwt`): la verificación de firma
    se prueba aparte en Rust; aquí interesa qué responde cada endpoint;
  - la identidad del equipo fija (la "Ubicación" PAdES la incluye).

El escenario es una sesión: cada paso puede depender de los anteriores (keys
creadas, dominios, auditoría). Los ids de las keys se enlazan por nombre
(`bind`) para que el arnés Rust pueda repetir la misma secuencia.

Salida: contracts/rest/session.json

Uso:
  uv run --python 3.12 --with httpx python scripts/fase5/capture_rest.py
  uv run --python 3.12 --with httpx python scripts/fase5/capture_rest.py --database-url postgresql://...
"""
from __future__ import annotations

import argparse
import functools
import http.server
import json
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "src"))
sys.path.insert(0, str(ROOT / "scripts" / "fase0"))

PKI = ROOT / "testdata" / "pki"
SOURCE = ROOT / "testdata" / "pdf" / "source"
OUT = ROOT / "contracts" / "rest" / "session.json"
PFX_PASSWORD = "prueba123"
PROJECT_ID = "td-project"

# Tokens de administración simulados (ver `_fake_jwt`).
ADMIN, USER, EXPIRED, BAD = "admin-token", "user-token", "expired-token", "bad-token"


# ---------------------------------------------------------------------------
# Escenario
# ---------------------------------------------------------------------------

def _sign(src: str, filename: str, **extra: Any) -> dict:
    body = {
        "url": f"<HTTP>/source/{src}",
        "filename": filename,
        "pfx_url": "<HTTP>/fir.pfx",
        "pfx_password": PFX_PASSWORD,
        "cargo": "Gerente General",
        "motivo": "Aprobación",
        "lugar": "Ayacucho Peru",
    }
    body.update(extra)
    return body


def steps() -> list[dict]:
    """Cada paso: name, method, path, auth, body, y opcionalmente bind / save_as."""
    adm = f"jwt:{ADMIN}"
    sgd = "key:sgd"
    return [
        {"name": "health", "method": "GET", "path": "/api/health"},
        # --- autenticación -------------------------------------------------
        {"name": "sign-no-auth", "method": "POST", "path": "/api/sign", "body": _sign("a4-1p.pdf", "a.pdf")},
        {"name": "sign-basic-auth", "method": "POST", "path": "/api/sign", "auth": "raw:Basic dXNlcjpwYXNz",
         "body": _sign("a4-1p.pdf", "a.pdf")},
        {"name": "sign-unknown-key", "method": "POST", "path": "/api/sign", "auth": "raw:Bearer tda_nope",
         "body": _sign("a4-1p.pdf", "a.pdf")},
        {"name": "admin-no-auth", "method": "GET", "path": "/api/admin/keys"},
        {"name": "admin-no-role", "method": "GET", "path": "/api/admin/keys", "auth": f"jwt:{USER}"},
        {"name": "admin-expired", "method": "GET", "path": "/api/admin/keys", "auth": f"jwt:{EXPIRED}"},
        {"name": "admin-bad-token", "method": "GET", "path": "/api/admin/keys", "auth": f"jwt:{BAD}"},
        {"name": "admin-api-key", "method": "GET", "path": "/api/admin/keys", "auth": "raw:Bearer tda_nope"},
        # --- keys ----------------------------------------------------------
        {"name": "create-key-missing-name", "method": "POST", "path": "/api/admin/keys", "auth": adm, "body": {}},
        {"name": "create-key", "method": "POST", "path": "/api/admin/keys", "auth": adm,
         "body": {"name": "SGD Backend"}},
        {"name": "list-keys", "method": "GET", "path": "/api/admin/keys", "auth": adm, "bind": {"sgd": "SGD Backend"}},
        {"name": "get-key", "method": "GET", "path": "/api/admin/keys/{sgd}", "auth": adm},
        {"name": "get-key-unknown", "method": "GET", "path": "/api/admin/keys/00000000-0000-0000-0000-000000000000",
         "auth": adm},
        {"name": "get-key-invalid-id", "method": "GET", "path": "/api/admin/keys/abc", "auth": adm},
        {"name": "update-key-empty", "method": "PATCH", "path": "/api/admin/keys/{sgd}", "auth": adm, "body": {}},
        {"name": "update-key-bad-expires", "method": "PATCH", "path": "/api/admin/keys/{sgd}", "auth": adm,
         "body": {"expires_at": "mañana"}},
        {"name": "add-domain-without-check", "method": "POST", "path": "/api/admin/keys/{sgd}/domains", "auth": adm,
         "body": {"domain": "127.0.0.1"}},
        # --- firma ---------------------------------------------------------
        {"name": "sign-first", "method": "POST", "path": "/api/sign", "auth": sgd,
         "body": _sign("a4-1p.pdf", "oficio.pdf", page_mode="first"), "save_as": "oficio.pdf"},
        {"name": "sign-visto-bueno", "method": "POST", "path": "/api/sign", "auth": sgd,
         "body": _sign("a4-3p.pdf", "informe.pdf", visto_bueno=True, page_mode="all")},
        {"name": "sign-list", "method": "POST", "path": "/api/sign", "auth": sgd,
         "body": _sign("a4-3p.pdf", "lista.pdf", page_mode="list", pages=[1, 3, 9])},
        {"name": "sign-utf8-filename", "method": "POST", "path": "/api/sign", "auth": sgd,
         "body": _sign("a4-1p.pdf", "resolución nº 5.pdf")},
        {"name": "sign-membrete", "method": "POST", "path": "/api/sign-membrete", "auth": sgd,
         "body": _sign("a4-1p.pdf", "membrete.pdf", lugar_y_fecha="Ayacucho, 29 de Mayo del 2026",
                       nombre_doc="OFICIO N° 000123-2026-GRA/GG")},
        {"name": "sign-membrete-missing-fields", "method": "POST", "path": "/api/sign-membrete", "auth": sgd,
         "body": _sign("a4-1p.pdf", "membrete.pdf")},
        {"name": "sign-missing-filename", "method": "POST", "path": "/api/sign", "auth": sgd,
         "body": {"url": "<HTTP>/source/a4-1p.pdf"}},
        {"name": "sign-no-signer", "method": "POST", "path": "/api/sign", "auth": sgd,
         "body": {"url": "<HTTP>/source/a4-1p.pdf", "filename": "x.pdf"}},
        {"name": "sign-source-404", "method": "POST", "path": "/api/sign", "auth": sgd,
         "body": _sign("no-existe.pdf", "x.pdf")},
        {"name": "audit", "method": "GET", "path": "/api/admin/audit", "auth": adm},
        {"name": "audit-page", "method": "GET", "path": "/api/admin/audit?limit=2&offset=1", "auth": adm},
        {"name": "sign-bad-password", "method": "POST", "path": "/api/sign", "auth": sgd,
         "body": _sign("a4-1p.pdf", "x.pdf", pfx_password="incorrecta")},
        # --- documentos y certificados ------------------------------------
        {"name": "signatures", "method": "POST", "path": "/api/signatures", "auth": sgd,
         "body": {"url": "<HTTP>/signed/oficio.pdf", "filename": "oficio[F].pdf"}},
        {"name": "signatures-unsigned", "method": "POST", "path": "/api/signatures", "auth": sgd,
         "body": {"url": "<HTTP>/source/a4-1p.pdf"}},
        {"name": "signatures-no-auth", "method": "POST", "path": "/api/signatures",
         "body": {"url": "<HTTP>/source/a4-1p.pdf"}},
        {"name": "validate", "method": "POST", "path": "/api/validate", "auth": sgd,
         "body": {"url": "<HTTP>/signed/oficio.pdf", "filename": "oficio[F].pdf"}},
        {"name": "validate-unsigned", "method": "POST", "path": "/api/validate", "auth": sgd,
         "body": {"url": "<HTTP>/source/a4-1p.pdf"}},
        {"name": "certificate-details", "method": "POST", "path": "/api/certificate-details", "auth": sgd,
         "body": {"pfx_url": "<HTTP>/fir.pfx", "pfx_password": PFX_PASSWORD}},
        {"name": "certificate-details-bad-password", "method": "POST", "path": "/api/certificate-details",
         "auth": sgd, "body": {"pfx_url": "<HTTP>/fir.pfx", "pfx_password": "incorrecta"}},
        {"name": "certificate-details-missing-url", "method": "POST", "path": "/api/certificate-details",
         "auth": sgd, "body": {}},
        # --- dominios permitidos ------------------------------------------
        {"name": "update-key-check-domains", "method": "PATCH", "path": "/api/admin/keys/{sgd}", "auth": adm,
         "body": {"check_domains": True}},
        {"name": "add-domain", "method": "POST", "path": "/api/admin/keys/{sgd}/domains", "auth": adm,
         "body": {"domain": "127.0.0.1"}},
        {"name": "add-domain-duplicate", "method": "POST", "path": "/api/admin/keys/{sgd}/domains", "auth": adm,
         "body": {"domain": "127.0.0.1"}},
        {"name": "get-key-with-domains", "method": "GET", "path": "/api/admin/keys/{sgd}", "auth": adm},
        {"name": "sign-allowed-domain", "method": "POST", "path": "/api/sign", "auth": sgd,
         "body": _sign("a4-1p.pdf", "permitido.pdf", page_mode="last")},
        {"name": "certificate-details-allowed-domain", "method": "POST", "path": "/api/certificate-details",
         "auth": sgd, "body": {"pfx_url": "<HTTP>/fir.pfx", "pfx_password": PFX_PASSWORD}},
        {"name": "remove-domain", "method": "DELETE", "path": "/api/admin/keys/{sgd}/domains/127.0.0.1",
         "auth": adm},
        {"name": "sign-forbidden-domain", "method": "POST", "path": "/api/sign", "auth": sgd,
         "body": _sign("a4-1p.pdf", "x.pdf")},
        {"name": "sign-pfx-without-host", "method": "POST", "path": "/api/sign", "auth": sgd,
         "body": _sign("a4-1p.pdf", "x.pdf", pfx_url="file:///etc/passwd")},
        {"name": "certificate-details-forbidden-domain", "method": "POST", "path": "/api/certificate-details",
         "auth": sgd, "body": {"pfx_url": "<HTTP>/fir.pfx"}},
        {"name": "update-key-many", "method": "PATCH", "path": "/api/admin/keys/{sgd}", "auth": adm,
         "body": {"name": "SGD Backend v2", "check_domains": False, "expires_at": "2099-01-01T00:00:00Z"}},
        {"name": "update-key-clear-expires", "method": "PATCH", "path": "/api/admin/keys/{sgd}", "auth": adm,
         "body": {"expires_at": None}},
        # --- expiración y revocación --------------------------------------
        {"name": "create-key-expiring", "method": "POST", "path": "/api/admin/keys", "auth": adm,
         "body": {"name": "Vencida"}},
        {"name": "list-keys-two", "method": "GET", "path": "/api/admin/keys", "auth": adm,
         "bind": {"old": "Vencida"}},
        {"name": "update-key-expired", "method": "PATCH", "path": "/api/admin/keys/{old}", "auth": adm,
         "body": {"expires_at": "2000-01-01T00:00:00+00:00"}},
        {"name": "sign-expired-key", "method": "POST", "path": "/api/sign", "auth": "key:old",
         "body": _sign("a4-1p.pdf", "x.pdf")},
        {"name": "revoke-key", "method": "DELETE", "path": "/api/admin/keys/{sgd}", "auth": adm},
        {"name": "revoke-key-again", "method": "DELETE", "path": "/api/admin/keys/{sgd}", "auth": adm},
        {"name": "sign-revoked-key", "method": "POST", "path": "/api/sign", "auth": sgd,
         "body": _sign("a4-1p.pdf", "x.pdf")},
        {"name": "update-revoked-key", "method": "PATCH", "path": "/api/admin/keys/{sgd}", "auth": adm,
         "body": {"name": "otra"}},
        {"name": "add-domain-revoked-key", "method": "POST", "path": "/api/admin/keys/{sgd}/domains", "auth": adm,
         "body": {"domain": "files.ejemplo.gob.pe"}},
        {"name": "remove-domain-unknown-key", "method": "DELETE",
         "path": "/api/admin/keys/00000000-0000-0000-0000-000000000000/domains/x.test", "auth": adm},
        {"name": "list-keys-final", "method": "GET", "path": "/api/admin/keys", "auth": adm},
        # Python ignora `check_domains` y `expires_at` al crear (desviación en Rust).
        {"name": "create-key-with-options", "method": "POST", "path": "/api/admin/keys", "auth": adm,
         "body": {"name": "Restringida", "check_domains": True, "expires_at": "2099-01-01T00:00:00Z"}},
        {"name": "list-keys-options", "method": "GET", "path": "/api/admin/keys", "auth": adm,
         "bind": {"opt": "Restringida"}},
        {"name": "get-key-options", "method": "GET", "path": "/api/admin/keys/{opt}", "auth": adm},
    ]


# ---------------------------------------------------------------------------
# Entorno
# ---------------------------------------------------------------------------

def _serve(directory: Path) -> tuple[http.server.ThreadingHTTPServer, str]:
    class Quiet(http.server.SimpleHTTPRequestHandler):
        def log_message(self, *_: Any) -> None:
            pass

    handler = functools.partial(Quiet, directory=str(directory))
    srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv, f"http://127.0.0.1:{srv.server_address[1]}"


def _postgres() -> tuple[str, str]:
    """Contenedor PostgreSQL efímero; devuelve (url, id del contenedor)."""
    cid = subprocess.check_output([
        "docker", "run", "-d", "--rm", "-e", "POSTGRES_PASSWORD=td", "-e", "POSTGRES_USER=td",
        "-e", "POSTGRES_DB=td", "-p", "127.0.0.1::5432", "postgres:16-alpine",
    ], text=True).strip()
    port = subprocess.check_output(["docker", "port", cid, "5432/tcp"], text=True).split(":")[-1].strip()
    for _ in range(60):
        ok = subprocess.run(["docker", "exec", cid, "pg_isready", "-U", "td", "-h", "127.0.0.1"],
                            capture_output=True).returncode == 0
        if ok:
            break
        time.sleep(0.5)
    time.sleep(1)
    return f"postgresql://td:td@127.0.0.1:{port}/td", cid


def _migrate(url: str) -> None:
    import asyncio

    import asyncpg

    async def run() -> None:
        conn = await asyncpg.connect(url)
        for path in sorted((ROOT / "src/tramitedoc_agent/db/migrations").glob("*.sql")):
            await conn.execute(path.read_text(encoding="utf-8"))
        await conn.close()

    asyncio.run(run())


def _install_stubs() -> None:
    import getpass
    import socket

    import jwt

    from tramitedoc_agent import auth, config
    from tramitedoc_agent.handlers import machine
    from tramitedoc_agent.signature.stamper import membrete_stamp, renderer, vector_stamp

    getpass.getuser = lambda: "tester"
    socket.gethostname = lambda: "td-capture"
    machine._local_ip = lambda: "10.0.0.10"

    # Sin logos instalados en el equipo: el resultado no depende de quien capture.
    missing = lambda: str(ROOT / "target" / "sin-assets")  # noqa: E731
    for mod in (config, membrete_stamp, renderer, vector_stamp):
        mod.get_assets_path = missing

    def _fake_jwt(token: str, issuer: str, audience: str | None) -> dict:
        role = f"urn:zitadel:iam:org:project:{PROJECT_ID}:roles"
        if token == ADMIN:
            return {"sub": "admin-1", role: {"admin": {}}}
        if token == USER:
            return {"sub": "user-1", role: {"viewer": {}}}
        if token == EXPIRED:
            raise jwt.ExpiredSignatureError("Signature has expired")
        raise jwt.InvalidTokenError("Not enough segments")

    auth._validate_jwt = _fake_jwt


# ---------------------------------------------------------------------------
# Normalización
# ---------------------------------------------------------------------------

_UUID = re.compile(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}")
_KEY = re.compile(r"^tda_[0-9a-f]{64}$")
_TS = re.compile(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?([+-]\d{2}:\d{2}|Z)$")
_SHA256 = re.compile(r"^[0-9a-f]{64}$")
_PDF_DATE = re.compile(r"^D?:?\d{14}[-+Z]")
_HEADERS = ("content-type", "content-disposition", "x-filename", "x-pages-stamped", "www-authenticate")
# Fechas fijas de la PKI de prueba: se conservan.
_FIXED_TS = {"not_before", "not_after"}


def _normalize(value: Any, http: str, ids: dict[str, str], key: str = "") -> Any:
    if isinstance(value, dict):
        return {k: _normalize(v, http, ids, k) for k, v in value.items()}
    if isinstance(value, list):
        return [_normalize(v, http, ids, key) for v in value]
    if not isinstance(value, str):
        return value
    if _KEY.match(value):
        return "<API_KEY>"
    if _TS.match(value) and key not in _FIXED_TS:
        return "<TS>"
    if key in ("pdf_hash", "pdf_sha256") and _SHA256.match(value):
        return "<SHA256>"
    if key == "date" and _PDF_DATE.match(value):
        return "<PDF_DATE>"
    for label, uid in ids.items():
        value = value.replace(uid, f"<ID:{label}>")
    return _UUID.sub("<UUID>", value).replace(http, "<HTTP>")


def _materialize(value: Any, http: str) -> Any:
    if isinstance(value, dict):
        return {k: _materialize(v, http) for k, v in value.items()}
    if isinstance(value, list):
        return [_materialize(v, http) for v in value]
    return value.replace("<HTTP>", http) if isinstance(value, str) else value


# ---------------------------------------------------------------------------
# Captura
# ---------------------------------------------------------------------------

def run(database_url: str | None) -> None:
    from fastapi.testclient import TestClient

    from tramitedoc_agent.config import Config

    cid = None
    if not database_url:
        database_url, cid = _postgres()
    work = Path(tempfile.mkdtemp(prefix="td-fase5-"))
    try:
        www = work / "www"
        (www / "source").mkdir(parents=True)
        (www / "signed").mkdir()
        for f in SOURCE.glob("*.pdf"):
            shutil.copy(f, www / "source" / f.name)
        from capture_ws import _make_pfx  # mismo PFX que la fase 0

        _make_pfx("fir", www / "fir.pfx")
        srv, http = _serve(www)

        _migrate(database_url)
        _install_stubs()
        from tramitedoc_agent.api.app import create_app

        cfg = Config(database_url=database_url, zitadel_issuer="https://issuer.test",
                     zitadel_project_id=PROJECT_ID, tsl_url="", logo_url="", tsa_url="")
        app = create_app(cfg)

        ids: dict[str, str] = {}
        keys: dict[str, str] = {}  # label → api key en claro
        created_by_name: dict[str, str] = {}  # nombre → api key en claro
        recorded: list[dict] = []
        with TestClient(app, raise_server_exceptions=False) as client:
            for step in steps():
                path = step["path"]
                for label, uid in ids.items():
                    path = path.replace("{" + label + "}", uid)
                headers = {}
                auth = step.get("auth")
                if auth and auth.startswith("jwt:"):
                    headers["Authorization"] = f"Bearer {auth[4:]}"
                elif auth and auth.startswith("key:"):
                    headers["Authorization"] = f"Bearer {keys[auth[4:]]}"
                elif auth and auth.startswith("raw:"):
                    headers["Authorization"] = auth[4:]
                kwargs = {"headers": headers}
                if "body" in step:
                    kwargs["json"] = _materialize(step["body"], http)
                resp = client.request(step["method"], path, **kwargs)

                ctype = resp.headers.get("content-type", "")
                if ctype.startswith("application/pdf"):
                    body: Any = {"pdf_bytes": len(resp.content)}
                    if step.get("save_as"):
                        (www / "signed" / step["save_as"]).write_bytes(resp.content)
                elif resp.content:
                    body = resp.json()
                else:
                    body = None
                if isinstance(body, dict) and _KEY.match(str(body.get("key", ""))):
                    created_by_name[body["name"]] = body["key"]
                for label, name in step.get("bind", {}).items():
                    ids[label] = next(k["id"] for k in body["keys"] if k["name"] == name)
                    keys[label] = created_by_name[name]

                recorded.append({
                    "name": step["name"],
                    "request": {k: step[k] for k in ("method", "path", "auth", "body", "bind", "save_as") if k in step},
                    "response": {
                        "status": resp.status_code,
                        "headers": {h: _normalize(resp.headers[h], http, ids)
                                    for h in _HEADERS if h in resp.headers},
                        "body": _normalize(body, http, ids),
                    },
                })
                print(f"  {resp.status_code}  {step['name']}")
        srv.shutdown()
    finally:
        shutil.rmtree(work, ignore_errors=True)
        if cid:
            subprocess.run(["docker", "rm", "-f", cid], capture_output=True)

    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps({
        "generator": "scripts/fase5/capture_rest.py (FastAPI del agente Python + PostgreSQL)",
        "zitadel_tokens": {"admin": ADMIN, "sin_rol": USER, "vencido": EXPIRED, "invalido": BAD},
        "pfx_password": PFX_PASSWORD,
        "steps": recorded,
    }, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"\n{len(recorded)} pasos → {OUT.relative_to(ROOT)}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--database-url", default=None, help="PostgreSQL vacío (por defecto, un contenedor efímero)")
    args = parser.parse_args()
    run(args.database_url)


if __name__ == "__main__":
    main()
