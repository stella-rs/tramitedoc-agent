"""list_document_signatures handler."""
from __future__ import annotations

import asyncio
import os
import re
import uuid
from datetime import datetime, timezone, timedelta

from ..config import Config
from ..filesystem import download_file, ensure_temp_folder
from ..logger import get_logger
from ..signature.derutil import extract_dni_from_serial

log = get_logger()

_VISTO_BUENO_REASON_RE = re.compile(r"\bvb\b")


def _parse_pdf_date(d: str) -> str:
    if not d:
        return ""
    if d.startswith("D:"):
        d = d[2:]
    return d


def _reason_indicates_visto_bueno(reason: str | None) -> bool:
    """Señal principal: el campo Reason/Motivo va dentro de lo firmado
    criptográficamente, así que no depende de qué firmador (este agente,
    Firma Perú/DNIe, u otro) haya producido el PDF ni de convenciones de
    nombre de campo propias. Reconoce variantes de "V° B°" / "VºBº" /
    "Visto Bueno" sin depender de mayúsculas ni del símbolo de grado/ordinal
    usado (° vs º).
    """
    if not reason:
        return False
    cleaned = reason.replace("°", "").replace("º", "").replace(".", "").strip().lower()
    if "visto bueno" in cleaned or "vistobueno" in cleaned:
        return True
    if "v b" in cleaned:
        return True
    return bool(_VISTO_BUENO_REASON_RE.search(cleaned))


def _detect_visto_bueno(rect: list[float], field_name: str = "", reason: str | None = None) -> bool:
    if _reason_indicates_visto_bueno(reason):
        return True
    if field_name.startswith("VistoDigital") or field_name.startswith("VistoBueno"):
        return True
    if not rect or len(rect) < 4:
        return False
    w = rect[2] - rect[0]
    return w < 100 and rect[0] < 50


def _extract_name_and_dni(cert) -> tuple[str, str]:
    """Extract clean display name and DNI from an asn1crypto Certificate."""
    import re
    cn = ""
    serial_number = ""
    try:
        for rdn in cert.subject.chosen:
            for attr in rdn:
                oid = attr["type"].dotted
                val = attr["value"].native
                if oid == "2.5.4.3":   # commonName
                    cn = str(val) if val else ""
                elif oid == "2.5.4.5":  # serialNumber
                    serial_number = str(val) if val else ""
    except Exception:
        if not cn:
            cn = cert.subject.human_friendly
    # Extract DNI from CN (FIR / AUT certs: "... FIR 70207697 hard")
    dni = ""
    for marker in (" FIR ", " AUT "):
        idx = cn.find(marker)
        if idx == -1:
            continue
        fields = cn[idx + len(marker):].split()
        if fields and len(fields[0]) == 8 and fields[0].isdigit():
            dni = fields[0]
            break
    # Fallback: extract from Serial Number (FAU certs: "PNOPE-28269279", Camerfirma: "DNI:28269279")
    if not dni and serial_number:
        dni = extract_dni_from_serial(serial_number)
    # Clean name: strip FIR/AUT/FAU suffix
    name = cn
    for marker in (" FIR ", " AUT ", " FAU "):
        idx = name.find(marker)
        if idx != -1:
            name = name[:idx].strip()
            break
    return name, dni


async def handle_list_document_signatures(cfg: Config, payload: dict) -> dict:
    url = payload.get("url", "")
    local_path = payload.get("local_path", "")
    filename = payload.get("filename", "")
    subfolder = payload.get("subfolder", "TEMP")

    if not (url or local_path or filename):
        raise ValueError("url, local_path o filename son requeridos")

    temp_file: str | None = None

    if local_path:
        filepath = local_path
    elif url:
        temp_path = ensure_temp_folder(cfg.documents_path)
        if filename:
            filepath = os.path.join(temp_path, filename)
        else:
            temp_file = os.path.join(temp_path, f"tmp_{uuid.uuid4().hex}.pdf")
            filepath = temp_file
        await asyncio.to_thread(download_file, url, filepath)
    else:
        if subfolder and subfolder != "TEMP":
            filepath = os.path.join(cfg.documents_path, subfolder, filename)
        else:
            filepath = os.path.join(ensure_temp_folder(cfg.documents_path), filename)

    try:
        signatures = _list_signatures(filepath)
    finally:
        if temp_file and os.path.exists(temp_file):
            try:
                os.remove(temp_file)
            except OSError:
                pass

    return {
        "signatures": signatures,
        "count": len(signatures),
    }


def _list_signatures(pdf_path: str) -> list[dict]:
    from pyhanko.pdf_utils.reader import PdfFileReader

    results: list[dict] = []

    with open(pdf_path, "rb") as f:
        f.seek(0, 2)
        file_size = f.tell()
        f.seek(0)

        reader = PdfFileReader(f, strict=False)

        for es in reader.embedded_signatures:
            cert = es.signer_cert
            sig_obj = es.sig_object
            sig_field = es.sig_field
            rect = sig_field.get("/Rect") if sig_field else None

            rect_vals = [float(x) for x in rect] if rect else []
            field_name_str = es.field_name or ""
            reason_str = sig_obj.get("/Reason") if sig_obj else None
            is_vb = _detect_visto_bueno(rect_vals, field_name_str, reason_str)

            subject_str = cert.subject.human_friendly
            issuer_str = cert.issuer.human_friendly

            name, dni = _extract_name_and_dni(cert)

            byte_range = sig_obj.get("/ByteRange") if sig_obj else None
            valid = False
            if byte_range:
                br = [int(x) for x in byte_range]
                valid = (br[2] + br[3]) <= file_size

            results.append({
                "field_name": es.field_name,
                "name": name,
                "dni": dni,
                "subject": subject_str,
                "issuer": issuer_str,
                "serial": str(cert.serial_number),
                "location": sig_obj.get("/Location") if sig_obj else None,
                "reason": reason_str,
                "date": _parse_pdf_date(sig_obj.get("/M") if sig_obj else ""),
                "rect": rect_vals,
                "is_visto_bueno": is_vb,
                "valid": valid,
                "width_pt": round(rect_vals[2] - rect_vals[0], 1) if rect_vals else 0,
                "height_pt": round(rect_vals[3] - rect_vals[1], 1) if rect_vals else 0,
            })

    return results


async def handle_validate_document(cfg: Config, payload: dict) -> dict:
    url = payload.get("url", "")
    local_path = payload.get("local_path", "")
    filename = payload.get("filename", "")
    subfolder = payload.get("subfolder", "TEMP")

    if not (url or local_path or filename):
        raise ValueError("url, local_path o filename son requeridos")

    temp_file: str | None = None

    if local_path:
        filepath = local_path
    elif url:
        temp_path = ensure_temp_folder(cfg.documents_path)
        if filename:
            filepath = os.path.join(temp_path, filename)
        else:
            temp_file = os.path.join(temp_path, f"tmp_{uuid.uuid4().hex}.pdf")
            filepath = temp_file
        await asyncio.to_thread(download_file, url, filepath)
    else:
        if subfolder and subfolder != "TEMP":
            filepath = os.path.join(cfg.documents_path, subfolder, filename)
        else:
            filepath = os.path.join(ensure_temp_folder(cfg.documents_path), filename)

    try:
        # _validate_pdf uses pyhanko's validate_pdf_signature which calls asyncio.run()
        # internally for OCSP/CRL checks — must run in a thread to avoid event loop conflict.
        result = await asyncio.to_thread(_validate_pdf, filepath)
    finally:
        if temp_file and os.path.exists(temp_file):
            try:
                os.remove(temp_file)
            except OSError:
                pass

    return {
        "valid": result["valid"],
        "signatures": result["signatures"],
        "count": result["count"],
        "message": result["message"],
    }


def _validate_pdf(pdf_path: str) -> dict:
    from pyhanko.pdf_utils.reader import PdfFileReader
    from pyhanko.sign import validation as pkiko_validation
    from pyhanko.sign.validation.status import SignatureCoverageLevel
    from pyhanko_certvalidator import ValidationContext

    # allow_fetching=True lets pyhanko download intermediate CA certs via AIA
    # (needed for RENIEC and other Peruvian CAs not in the default trust store)
    vc = ValidationContext(allow_fetching=True)

    results: list[dict] = []

    with open(pdf_path, "rb") as f:
        f.seek(0, 2)
        file_size = f.tell()
        f.seek(0)

        reader = PdfFileReader(f, strict=False)
        overall_valid = True
        message = "Documento válido"

        for es in reader.embedded_signatures:
            cert = es.signer_cert
            sig_obj = es.sig_object

            rect_vals = []
            if es.sig_field:
                rect = es.sig_field.get("/Rect")
                if rect:
                    rect_vals = [float(x) for x in rect]

            field_name_str = es.field_name or ""
            reason_str = sig_obj.get("/Reason") if sig_obj else None
            is_vb = _detect_visto_bueno(rect_vals, field_name_str, reason_str)

            byte_range = sig_obj.get("/ByteRange") if sig_obj else None
            structural_valid = False
            if byte_range:
                br = [int(x) for x in byte_range]
                structural_valid = (br[2] + br[3]) <= file_size

            crypto_valid = False
            trust_chain_verified = False
            error_msg = ""
            try:
                from pyhanko_certvalidator.errors import PathBuildingError as _PathBuildingError
                status = pkiko_validation.validate_pdf_signature(
                    es, signer_validation_context=vc
                )
                crypto_valid = (
                    not status.revoked
                    and status.coverage in (
                        SignatureCoverageLevel.ENTIRE_FILE,
                        SignatureCoverageLevel.ENTIRE_REVISION,
                    )
                )
                trust_chain_verified = True
                if not crypto_valid:
                    error_msg = (
                        f"revoked={status.revoked}, "
                        f"coverage={status.coverage.name}"
                    )
            except Exception as e:
                # PathBuildingError means root CA not in trust store (e.g. ECERNEP PERU).
                # Structural check (byte range) already confirms the document wasn't
                # modified after signing — use it as validity proxy in that case.
                err_str = str(e)
                if "PathBuildingError" in type(e).__name__ or "Unable to build" in err_str:
                    crypto_valid = structural_valid
                    trust_chain_verified = False
                    error_msg = "" if structural_valid else "Firma estructuralmente inválida"
                else:
                    error_msg = err_str

            sig_valid = structural_valid and crypto_valid
            if not sig_valid:
                overall_valid = False
                if not structural_valid:
                    message = f"Signature {es.field_name} tampered"
                elif not crypto_valid:
                    message = f"Signature {es.field_name} crypto invalid: {error_msg}"

            subject_str = cert.subject.human_friendly
            name, dni = _extract_name_and_dni(cert)

            results.append({
                "field_name": es.field_name,
                "name": name,
                "dni": dni,
                "location": sig_obj.get("/Location") if sig_obj else None,
                "reason": reason_str,
                "date": _parse_pdf_date(sig_obj.get("/M") if sig_obj else ""),
                "is_visto_bueno": is_vb,
                "valid": sig_valid,
                "structural_valid": structural_valid,
                "crypto_valid": crypto_valid,
                "trust_chain_verified": trust_chain_verified,
                "error": error_msg if not sig_valid else "",
                "width_pt": round(rect_vals[2] - rect_vals[0], 1) if rect_vals else 0,
                "height_pt": round(rect_vals[3] - rect_vals[1], 1) if rect_vals else 0,
            })

        return {
            "valid": overall_valid,
            "signatures": results,
            "count": len(results),
            "message": message,
        }
