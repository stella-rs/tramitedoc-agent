"""Congela el contrato WebSocket del agente Python y genera el corpus golden.

Ejecuta el dispatcher REAL (`tramitedoc_agent.server._dispatch`) en proceso, con:
  - un servidor HTTP local que sirve los PDFs de prueba, el logo y un PFX de prueba;
  - un `documents_path` temporal;
  - stubs SOLO para lo que depende del equipo o del hardware: abrir archivos o
    carpetas con el SO, apps de firma instaladas, almacén de certificados / DNIe,
    conversión con LibreOffice/Word.

Toda la firma pasa por pyHanko de verdad (vía `pfx_url`), así que los PDFs
resultantes son la referencia contra la que se comparará el motor PAdES de Rust.

Salidas:
  contracts/ws/cases/*.json     request + response normalizado por caso
  testdata/golden/*.pdf         PDFs firmados por la versión Python
  testdata/golden/manifest.json metadatos del corpus

Uso:
  uv run python scripts/fase0/capture_ws.py                 # sin TSA
  uv run python scripts/fase0/capture_ws.py --tsa-url URL   # agrega casos PAdES-B-T
"""
from __future__ import annotations

import argparse
import asyncio
import base64
import functools
import hashlib
import http.server
import json
import re
import shutil
import sys
import tempfile
import threading
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Callable

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "src"))

from cryptography import x509  # noqa: E402
from cryptography.hazmat.primitives import serialization  # noqa: E402
from cryptography.hazmat.primitives.serialization import pkcs12  # noqa: E402

PKI = ROOT / "testdata" / "pki"
SOURCE = ROOT / "testdata" / "pdf" / "source"
GOLDEN = ROOT / "testdata" / "golden"
CASES = ROOT / "contracts" / "ws" / "cases"
ASSETS = ROOT / "configs" / "assets"
PFX_PASSWORD = "prueba123"
YEAR = "2020"  # año explícito en los requests; el año actual se normaliza a <YEAR>
CURRENT_YEAR = str(datetime.now().year)


# ---------------------------------------------------------------------------
# Entorno de captura
# ---------------------------------------------------------------------------

def _make_pfx(name: str, dest: Path) -> None:
    cert = x509.load_pem_x509_certificate((PKI / f"{name}.pem").read_bytes())
    key = serialization.load_pem_private_key((PKI / f"{name}.key.pem").read_bytes(), None)
    ca = x509.load_pem_x509_certificate((PKI / "root-ca.pem").read_bytes())
    dest.write_bytes(pkcs12.serialize_key_and_certificates(
        name.encode(), key, cert, [ca],
        serialization.BestAvailableEncryption(PFX_PASSWORD.encode()),
    ))


def _serve(directory: Path) -> tuple[http.server.ThreadingHTTPServer, str]:
    class Quiet(http.server.SimpleHTTPRequestHandler):
        def log_message(self, *_: Any) -> None:
            pass

    handler = functools.partial(Quiet, directory=str(directory))
    srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv, f"http://127.0.0.1:{srv.server_address[1]}"


@dataclass
class Env:
    docs: Path
    http: str
    opened: list[str] = field(default_factory=list)
    card_present: bool = True
    keychain_present: bool = True


# Contenido simulado de la tarjeta DNIe y del Keychain (en este orden).
DNIE_TRAILING = b"\x90\x00\xff\xff"
KEYCHAIN_CERTS = ["fau", "apple-dev", "root-ca", "noku", "expired"]


def _der(name: str) -> bytes:
    cert = x509.load_pem_x509_certificate((PKI / f"{name}.pem").read_bytes())
    return cert.public_bytes(serialization.Encoding.DER)


def _keychain_id(name: str) -> str:
    return "keychain-" + hashlib.sha1(_der(name)).hexdigest()


def _install_stubs(env: Env) -> None:
    """Reemplaza solo lo que depende del equipo; el resto es código real."""
    from tramitedoc_agent.handlers import files, folder
    from tramitedoc_agent.launcher import detector
    from tramitedoc_agent.models import SignApp

    # Identidad del equipo fija: la "Ubicación" PAdES (_build_audit_location)
    # incluye usuario, IP y hostname, y no deben quedar datos reales en el repo.
    import getpass
    import socket

    from tramitedoc_agent.handlers import machine

    getpass.getuser = lambda: "tester"
    socket.gethostname = lambda: "td-capture"
    machine._local_ip = lambda: "10.0.0.10"

    files.open_file = lambda p: env.opened.append(p)
    folder.open_folder = lambda p: env.opened.append(p)

    detector.get_sign_apps = lambda: [
        SignApp(id="refirma", name="ReFirma PDF", path="C:\\Program Files\\ReFirma\\ReFirma.exe",
                version="1.5.4", is_default=True),
    ]

    # Certificados: se simula SOLO el hardware (tarjeta DNIe) y el Keychain;
    # el modelo, los filtros y los ids los arma el código real del agente.
    from tramitedoc_agent.signature.certificates import macos, unix
    from tramitedoc_agent.signature.dnie.version import DnieVersion

    class _FakeCard:
        def __enter__(self) -> "_FakeCard":
            return self

        def __exit__(self, *_: Any) -> None:
            pass

    def fake_open_card() -> _FakeCard:
        if not env.card_present:
            raise RuntimeError("No se detectó ningún lector de tarjetas")
        return _FakeCard()

    unix.open_card = fake_open_card
    unix.detect_version = lambda _card: DnieVersion.V2
    # Las lecturas APDU reales traen bytes de relleno después del DER.
    unix.read_cert_v2 = lambda _card: _der("fir") + DNIE_TRAILING

    keychain = [_der(n) for n in KEYCHAIN_CERTS]
    macos._list_identities = lambda: list(range(len(keychain))) if env.keychain_present else []
    macos._identity_cert_der = lambda i: keychain[i]

    def no_converter(*_: Any) -> str:
        raise RuntimeError("sin software de conversión (stub de captura)")

    files._convert_docx_to_pdf = no_converter


# ---------------------------------------------------------------------------
# Normalización: hace las respuestas estables entre ejecuciones y equipos
# ---------------------------------------------------------------------------

_PDF_DATE = re.compile(r"^D?:?\d{14}[-+Z]")
_VOLATILE_KEYS = {
    "hostname", "username", "ip_address", "mac_address", "platform_release",
    "platform_version", "architecture",
}


def _normalize(value: Any, env: Env, key: str = "") -> Any:
    if isinstance(value, dict):
        return {k: _normalize(v, env, k) for k, v in value.items()}
    if isinstance(value, list):
        return [_normalize(v, env, key) for v in value]
    if not isinstance(value, str):
        return value
    if key in _VOLATILE_KEYS:
        return f"<{key.upper()}>"
    if key in ("version", "agent_version"):
        return "<VERSION>"
    if key == "platform":
        return "<PLATFORM>"
    if key == "data" and len(value) > 64:
        try:  # estricto: `certificate_details` usa `data` para un JSON en texto
            return f"<base64:{len(base64.b64decode(value, validate=True))}>"
        except ValueError:
            pass
    if key == "date" and _PDF_DATE.match(value):
        return "<PDF_DATE>"
    value = value.replace(str(env.docs), "<DOCS>").replace(env.http, "<HTTP>")
    value = value.replace(f"<DOCS>/{CURRENT_YEAR}", "<DOCS>/<YEAR>")
    return value.replace("\\", "/") if "<DOCS>" in value else value


# ---------------------------------------------------------------------------
# Casos
# ---------------------------------------------------------------------------

@dataclass
class Case:
    name: str
    description: str
    request: Any                      # dict, o str para JSON inválido
    golden: str | None = None         # nombre del PDF golden a guardar (TEMP/<filename firmado>)
    setup: Callable[[Env], None] | None = None


def _sign(env: Env, src: str, filename: str, pfx: str = "fir", **extra: Any) -> dict:
    req = {
        "action": "sign_document",
        "url": f"{env.http}/source/{src}",
        "filename": filename,
        "pfx_url": f"{env.http}/{pfx}.pfx",
        "pfx_password": PFX_PASSWORD,
        "logo_url": f"{env.http}/assets/logo.png",
        "cargo": "Especialista de Pruebas",
        "ruc": "20123456789",
        "motivo": "Soy el autor del documento",
        "lugar": "Ayacucho, Peru",
    }
    req.update(extra)
    return req


def _put(env: Env, rel: str, data: bytes) -> None:
    p = env.docs / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_bytes(data)


def build_cases(env: Env, tsa_url: str | None) -> list[Case]:
    a4 = (SOURCE / "a4-1p.pdf").read_bytes()
    cases: list[Case] = [
        # --- protocolo y errores genéricos ---
        Case("protocol-invalid-json", "Texto que no es JSON", "{not json"),
        Case("protocol-not-object", "JSON válido que no es objeto", "[1, 2, 3]"),
        Case("protocol-unknown-command", "Acción desconocida", {"action": "does_not_exist"}),
        Case("protocol-missing-action", "Sin campo action", {"foo": "bar"}),

        # --- sistema ---
        Case("health_check", "Estado del agente", {"action": "health_check"}),
        Case("get_machine_info", "Información del equipo (no documentado en api-websocket.md)",
             {"action": "get_machine_info"}),
        Case("list_sign_apps", "Apps de firma instaladas (stub)", {"action": "list_sign_apps"}),

        # --- certificados (tarjeta DNIe y Keychain simulados; modelo real) ---
        Case("list_certificates", "DNIe + Keychain (con filtros de firma)", {"action": "list_certificates", "can": ""}),
        Case("list_certificates-can", "CAN filtra el Keychain por DNI; el DNIe no se filtra",
             {"action": "list_certificates", "can": "87654321"}),
        Case("list_certificates-no-card", "Sin lector: solo el Keychain", {"action": "list_certificates"},
             setup=lambda e: setattr(e, "card_present", False)),
        Case("list_certificates-empty", "Sin lector ni identidades", {"action": "list_certificates"},
             setup=lambda e: (setattr(e, "card_present", False), setattr(e, "keychain_present", False))),
        Case("certificate_details-dnie", "Detalle del certificado del DNIe",
             {"action": "certificate_details", "certificate_id": "12345678-1001"}),
        Case("certificate_details-keychain", "Detalle de una identidad del Keychain",
             {"action": "certificate_details", "certificate_id": _keychain_id("fau")}),
        Case("certificate_details-unknown-keychain", "Id de Keychain inexistente",
             {"action": "certificate_details", "certificate_id": "keychain-" + "0" * 40}),
        Case("certificate_details-unknown",
             "Id desconocido: en macOS/Linux se lee el DNIe, sin comparar el id",
             {"action": "certificate_details", "certificate_id": "NOPE"}),
        Case("certificate_details-no-card", "Id desconocido y sin lector",
             {"action": "certificate_details", "certificate_id": "NOPE"},
             setup=lambda e: setattr(e, "card_present", False)),
        Case("certificate_details-missing-id", "Sin certificate_id", {"action": "certificate_details"}),

        # --- archivos ---
        Case("download_to_temp", "Descargar a TEMP", {
            "action": "download_to_temp", "url": f"{env.http}/source/a4-1p.pdf", "filename": "descarga.pdf"}),
        Case("download_to_temp-missing-params", "Sin url", {"action": "download_to_temp", "filename": "x.pdf"}),
        Case("download_and_open", "Descargar y abrir (year explícito)", {
            "action": "download_and_open", "url": f"{env.http}/source/a4-1p.pdf",
            "filename": "abrir.pdf", "year": YEAR}),
        Case("download_and_open-subfolder-ignored",
             "El doc menciona `subfolder`, pero el código usa `year`: subfolder se ignora", {
                 "action": "download_and_open", "url": f"{env.http}/source/a4-1p.pdf",
                 "filename": "abrir2.pdf", "subfolder": "OTRA"}),
        Case("open_base64_doc", "Guardar base64 y abrir", {
            "action": "open_base64_doc", "filename": "b64.pdf", "year": YEAR,
            "data": base64.b64encode(a4).decode()}),
        Case("open_base64_doc-missing-data", "Sin data", {"action": "open_base64_doc", "filename": "b64.pdf"}),
        Case("read_file", "Leer archivo por subfolder", {
            "action": "read_file", "filename": "b64.pdf", "subfolder": YEAR}),
        Case("read_file-not-found", "Archivo inexistente", {
            "action": "read_file", "filename": "no-existe.pdf", "subfolder": YEAR}),
        Case("open_folder", "Abrir carpeta del año", {"action": "open_folder", "subfolder": YEAR}),
        Case("open_folder-root", "Abrir raíz", {"action": "open_folder"}),
        Case("open_folder-not-found", "Carpeta inexistente", {"action": "open_folder", "subfolder": "NOPE"}),
        Case("convert_to_pdf-fallback", "Sin conversor: devuelve el PDF existente con el mismo nombre", {
            "action": "convert_to_pdf", "filename": "informe.docx", "subfolder": YEAR},
             setup=lambda e: (_put(e, f"{YEAR}/informe.docx", b"PK\x03\x04 docx de prueba"),
                              _put(e, f"{YEAR}/informe.pdf", a4))),
        Case("convert_to_pdf-no-fallback", "Sin conversor ni PDF previo", {
            "action": "convert_to_pdf", "filename": "solo.docx", "subfolder": YEAR},
             setup=lambda e: _put(e, f"{YEAR}/solo.docx", b"PK\x03\x04 docx de prueba")),

        # --- firma ---
        Case("sign_document-missing-params", "Sin url ni filename", {"action": "sign_document"}),
        Case("sign_document-missing-signer", "Sin certificate_id ni pfx_url", {
            "action": "sign_document", "url": f"{env.http}/source/a4-1p.pdf", "filename": "x.pdf"}),
        Case("sign_document-bad-pfx-password", "Contraseña de PFX incorrecta",
             _sign(env, "a4-1p.pdf", "badpwd.pdf", pfx_password="incorrecta")),
        Case("sign_document-a4-default", "A4 1 página, page_mode por defecto (all)",
             _sign(env, "a4-1p.pdf", "a4-default.pdf"), golden="a4-default[F].pdf"),
        Case("sign_document-3p-last", "3 páginas, solo la última",
             _sign(env, "a4-3p.pdf", "3p-last.pdf", page_mode="last"), golden="3p-last[F].pdf"),
        Case("sign_document-3p-first", "3 páginas, solo la primera",
             _sign(env, "a4-3p.pdf", "3p-first.pdf", page_mode="first"), golden="3p-first[F].pdf"),
        Case("sign_document-3p-all", "3 páginas, todas (una firma por página)",
             _sign(env, "a4-3p.pdf", "3p-all.pdf", page_mode="all"), golden="3p-all[F].pdf"),
        Case("sign_document-3p-list", "3 páginas, lista [1, 3]",
             _sign(env, "a4-3p.pdf", "3p-list.pdf", page_mode="list", pages=[1, 3]), golden="3p-list[F].pdf"),
        Case("sign_document-position", "Posición explícita stamp_x/stamp_y",
             _sign(env, "a4-1p.pdf", "pos.pdf", stamp_x=0.1, stamp_y=0.5), golden="pos[F].pdf"),
        Case("sign_document-letter", "Tamaño carta",
             _sign(env, "letter-1p.pdf", "letter.pdf"), golden="letter[F].pdf"),
        Case("sign_document-rotated", "Página con /Rotate 90",
             _sign(env, "a4-rotated.pdf", "rotated.pdf"), golden="rotated[F].pdf"),
        Case("sign_document-form", "PDF con AcroForm existente",
             _sign(env, "a4-form.pdf", "form.pdf"), golden="form[F].pdf"),
        Case("sign_document-utf8", "Texto con tildes y ñ en el sello",
             _sign(env, "a4-utf8.pdf", "utf8.pdf", cargo="Jefa de Área de Señalización",
                   motivo="Doy conformidad — revisión técnica"), golden="utf8[F].pdf"),
        Case("sign_document-fau", "Certificado FAU (DNI en serialNumber)",
             _sign(env, "a4-1p.pdf", "fau.pdf", pfx="fau"), golden="fau[F].pdf"),
        Case("sign_document-visto-bueno", "Visto bueno",
             _sign(env, "a4-1p.pdf", "vb.pdf", visto_bueno=True, motivo="Doy V° B°"), golden="vb[F].pdf"),
        Case("sign_document-membrete-solo", "Numerador (membrete_solo)",
             _sign(env, "a4-1p.pdf", "num.pdf", membrete_solo=True,
                   nombre_doc="RESOLUCIÓN N° 000123-2026-GRA/GG", lugar_y_fecha="Ayacucho, 04 de noviembre del 2026"),
             golden="num[F].pdf"),
        Case("sign_document-broken-xref", "PDF con xref rota",
             _sign(env, "broken-xref.pdf", "broken.pdf")),
        Case("sign_membrete_document", "Firma con membrete", {
            **_sign(env, "a4-1p.pdf", "membrete.pdf"), "action": "sign_membrete_document",
            "nombre_doc": "CARTA N° 000078-2026-GRA/GG-ORADM",
            "lugar_y_fecha": "Ayacucho, 04 de noviembre del 2026"}, golden="membrete[F].pdf"),
        Case("sign_membrete_document-missing-fields", "Sin nombre_doc / lugar_y_fecha", {
            **_sign(env, "a4-1p.pdf", "membrete2.pdf"), "action": "sign_membrete_document"}),
    ]

    # Firmas múltiples: se firma (local_path) sobre la salida de un caso anterior.
    def chain(name: str, desc: str, base: str, out: str, **extra: Any) -> Case:
        req = _sign(env, "a4-1p.pdf", out, **extra)
        req.pop("url")
        req["local_path"] = str(env.docs / "TEMP" / base)
        return Case(name, desc, req, golden=out.replace(".pdf", "[F].pdf"))

    cases += [
        chain("sign_document-second-signature", "Segunda firma sobre un PDF ya firmado (local_path)",
              "a4-default[F].pdf", "a4-second.pdf", pfx="fau"),
        chain("sign_document-vb-stack", "Segundo visto bueno: se apila sobre el primero",
              "vb[F].pdf", "vb-stack.pdf", visto_bueno=True, pfx="fau", motivo="Doy V° B°"),
        chain("sign_document-vb-orden", "Visto bueno con vb_orden=3 (slot fijo)",
              "vb[F].pdf", "vb-orden3.pdf", visto_bueno=True, vb_orden=3, motivo="Doy V° B°"),
    ]

    if tsa_url:
        cases.append(Case("sign_document-tsa", "PAdES-B-T con sello de tiempo",
                          _sign(env, "a4-1p.pdf", "tsa.pdf", tsa_url=tsa_url), golden="tsa[F].pdf"))

    # Lectura y validación sobre lo firmado.
    for target in ["a4-default[F].pdf", "3p-all[F].pdf", "vb-stack[F].pdf", "a4-second[F].pdf"]:
        slug = target.replace("[F]", "-F").removesuffix(".pdf")
        cases.append(Case(f"list_document_signatures-{slug}", f"Firmas de {target}",
                          {"action": "list_document_signatures", "filename": target, "subfolder": "TEMP"}))
        cases.append(Case(f"validate_document-{slug}", f"Validación de {target}",
                          {"action": "validate_document", "filename": target, "subfolder": "TEMP"}))
    cases += [
        Case("list_document_signatures-unsigned", "PDF sin firmas", {
            "action": "list_document_signatures", "url": f"{env.http}/source/a4-1p.pdf"}),
        Case("validate_document-unsigned", "Validar PDF sin firmas", {
            "action": "validate_document", "url": f"{env.http}/source/a4-1p.pdf"}),
        Case("validate_document-tampered", "PDF firmado y alterado después", {
            "action": "validate_document", "filename": "tampered.pdf", "subfolder": "TEMP"},
             setup=_tamper),
        Case("list_document_signatures-missing-params", "Sin url ni filename",
             {"action": "list_document_signatures"}),
    ]
    return cases


def _tamper(env: Env) -> None:
    """Cambia un byte dentro del rango firmado de a4-default[F].pdf."""
    data = bytearray((env.docs / "TEMP" / "a4-default[F].pdf").read_bytes())
    i = data.index(b"Pagina 1")
    data[i:i + 8] = b"PAGINA 9"
    (env.docs / "TEMP" / "tampered.pdf").write_bytes(bytes(data))


# ---------------------------------------------------------------------------
# Ejecución
# ---------------------------------------------------------------------------

async def run(tsa_url: str | None, only: list[str]) -> None:
    from tramitedoc_agent import server
    from tramitedoc_agent.config import Config

    work = Path(tempfile.mkdtemp(prefix="td-fase0-"))
    www = work / "www"
    (www / "source").mkdir(parents=True)
    (www / "assets").mkdir()
    for f in SOURCE.glob("*.pdf"):
        shutil.copy(f, www / "source" / f.name)
    shutil.copy(ASSETS / "logo.png", www / "assets" / "logo.png")
    _make_pfx("fir", www / "fir.pfx")
    _make_pfx("fau", www / "fau.pfx")

    srv, base = _serve(www)
    docs = work / "docs"
    (docs / YEAR).mkdir(parents=True)
    (docs / "TEMP").mkdir()
    env = Env(docs=docs, http=base)
    _install_stubs(env)
    cfg = Config(documents_path=str(docs), tsl_url="", logo_url="", tsa_url="")

    if only:
        # Captura parcial: reemplaza solo esos fixtures, sin tocar el corpus golden.
        for old in CASES.glob("*.json"):
            if any(old.stem.startswith(p) for p in only):
                old.unlink()
    else:
        for old in CASES.glob("*.json"):
            old.unlink()
        for old in GOLDEN.glob("*.pdf"):
            old.unlink()
    GOLDEN.mkdir(parents=True, exist_ok=True)

    manifest: list[dict] = []
    for case in build_cases(env, tsa_url):
        if only and not any(case.name.startswith(p) for p in only):
            continue
        env.card_present = env.keychain_present = True
        if case.setup:
            case.setup(env)
        env.opened.clear()
        raw = case.request if isinstance(case.request, str) else json.dumps(case.request, ensure_ascii=False)
        response = json.loads(await server._dispatch(cfg, raw))

        fixture: dict[str, Any] = {
            "name": case.name,
            "description": case.description,
            "request": _normalize(case.request, env) if not isinstance(case.request, str) else case.request,
            "response": _normalize(response, env),
        }
        if env.opened:
            fixture["side_effects"] = {"opened": [_normalize(p, env, "path") for p in env.opened]}
        (CASES / f"{case.name}.json").write_text(
            json.dumps(fixture, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

        status = response.get("status")
        print(f"  {status:8} {case.name}")
        if case.golden and status == "success":
            signed = Path(response["path"])
            shutil.copy(signed, GOLDEN / case.golden)
            manifest.append({
                "file": case.golden,
                "case": case.name,
                "description": case.description,
                "pages_stamped": response.get("pages_stamped"),
                "sha256": hashlib.sha256(signed.read_bytes()).hexdigest(),
            })
        elif case.golden:
            print(f"    !! se esperaba un PDF golden y la firma falló: {response.get('message')}")

    if only:
        srv.shutdown()
        shutil.rmtree(work, ignore_errors=True)
        print("\ncaptura parcial: corpus golden sin cambios")
        return

    (GOLDEN / "manifest.json").write_text(json.dumps({
        "generated_at": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "generator": "scripts/fase0/capture_ws.py (agente Python + pyHanko)",
        "trust_anchor": "testdata/pki/root-ca.pem (SOLO PRUEBAS)",
        "pfx_password": PFX_PASSWORD,
        "files": manifest,
    }, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    srv.shutdown()
    shutil.rmtree(work, ignore_errors=True)
    print(f"\n{len(list(CASES.glob('*.json')))} fixtures, {len(manifest)} PDFs golden")


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--tsa-url", default=None, help="TSA RFC 3161 para los casos PAdES-B-T")
    parser.add_argument("--only", nargs="*", default=[], metavar="PREFIJO",
                        help="capturar solo los casos cuyo nombre empieza así (no toca el corpus golden)")
    args = parser.parse_args()
    asyncio.run(run(args.tsa_url, args.only))


if __name__ == "__main__":
    main()
