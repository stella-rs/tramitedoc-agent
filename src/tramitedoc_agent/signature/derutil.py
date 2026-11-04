"""ASN.1/DER utilities for extracting data from raw certificate bytes.

Mirrors Go's internal/signature/derutil/*.go.
"""
from __future__ import annotations

import re
import struct


# ---------------------------------------------------------------------------
# BER length decoding
# ---------------------------------------------------------------------------

def decode_ber_length(data: bytes, pos: int) -> tuple[int, int]:
    """Return (length, bytes_consumed). Returns (0, 0) on error."""
    if pos >= len(data):
        return 0, 0
    first = data[pos]
    if first & 0x80 == 0:
        return int(first), 1
    num_bytes = first & 0x7F
    if num_bytes == 0 or pos + 1 + num_bytes > len(data):
        return 0, 0
    length = int.from_bytes(data[pos + 1 : pos + 1 + num_bytes], "big")
    return length, 1 + num_bytes


def trim_to_valid_der(data: bytes) -> bytes:
    """Trim data to the exact DER SEQUENCE length."""
    if len(data) < 4 or data[0] != 0x30:
        return data
    total_len, bytes_read = decode_ber_length(data, 1)
    if bytes_read == 0:
        return data
    end = 1 + bytes_read + total_len
    if end > len(data):
        return data
    return data[:end]


# ---------------------------------------------------------------------------
# SEQUENCE helpers
# ---------------------------------------------------------------------------

def unwrap_sequence(data: bytes) -> bytes:
    if len(data) < 2:
        raise ValueError("datos muy cortos")
    if data[0] != 0x30:
        raise ValueError(f"esperaba SEQUENCE (0x30), encontré 0x{data[0]:02X}")
    length, bytes_read = decode_ber_length(data, 1)
    if bytes_read == 0:
        raise ValueError("longitud BER inválida")
    start = 1 + bytes_read
    if start + length > len(data):
        raise ValueError(f"datos truncados: necesito {start + length}, tengo {len(data)}")
    return data[start : start + length]


def skip_tlv(data: bytes) -> bytes:
    if len(data) < 2:
        raise ValueError("datos muy cortos para skip_tlv")
    length, bytes_read = decode_ber_length(data, 1)
    if bytes_read == 0:
        raise ValueError("longitud inválida en skip_tlv")
    skip = 1 + bytes_read + length
    if skip > len(data):
        raise ValueError(f"skip={skip} excede len={len(data)}")
    return data[skip:]


# ---------------------------------------------------------------------------
# CN extraction
# ---------------------------------------------------------------------------

_OID_CN = bytes([0x06, 0x03, 0x55, 0x04, 0x03])
_VALID_STRING_TAGS = {0x0C, 0x13, 0x14, 0x16, 0x1E}


def _latin1_to_str(b: bytes) -> str:
    return "".join(chr(v) for v in b)


def extract_cn_from_asn1(data: bytes) -> str:
    for i in range(len(data) - len(_OID_CN)):
        if data[i : i + len(_OID_CN)] != _OID_CN:
            continue
        pos = i + len(_OID_CN)
        if pos >= len(data) or data[pos] not in _VALID_STRING_TAGS:
            continue
        pos += 1
        length, bytes_read = decode_ber_length(data, pos)
        if bytes_read == 0 or length == 0:
            continue
        pos += bytes_read
        if pos + length > len(data):
            continue
        cn = _latin1_to_str(data[pos : pos + length])
        if " FIR " in cn or " AUT " in cn:
            return cn
    return ""


# ---------------------------------------------------------------------------
# DNI extraction
# ---------------------------------------------------------------------------

def extract_dni_from_cn(cn: str) -> str:
    for marker in (" FIR ", " AUT "):
        idx = cn.find(marker)
        if idx == -1:
            continue
        fields = cn[idx + len(marker) :].split()
        if fields and len(fields[0]) == 8 and fields[0].isdigit():
            return fields[0]
    return ""


# serialNumber del sujeto: RENIEC usa "PNOPE-12345678" (persona) o "PNOJ-..."; otras ECs
# acreditadas, como Camerfirma, "DNI:12345678".
_SERIAL_DNI_RE = re.compile(r"^(?:PNOPE|PNOJ|DNI)[-:\s]*(\d{8})$", re.IGNORECASE)


def extract_dni_from_serial(serial_number: str) -> str:
    match = _SERIAL_DNI_RE.match(serial_number.strip())
    return match.group(1) if match else ""


def extract_dni_from_raw(data: bytes) -> str:
    printable = "".join(chr(b) if 0x20 <= b <= 0x7E else " " for b in data)
    return extract_dni_from_cn(printable)


def clean_cn(cn: str) -> str:
    for marker in (" FIR ", " AUT "):
        idx = cn.find(marker)
        if idx != -1:
            return cn[:idx].strip()
    return cn.strip()


# ---------------------------------------------------------------------------
# Public key extraction from raw DER
# ---------------------------------------------------------------------------

def find_subject_public_key_info(tbs: bytes) -> bytes:
    pos = tbs
    if pos and pos[0] == 0xA0:
        pos = skip_tlv(pos)

    for field_name, expected_tag in [
        ("serialNumber", 0x02),
        ("signatureAlg", 0x30),
        ("issuer", 0x30),
        ("validity", 0x30),
        ("subject", 0x30),
    ]:
        if not pos or pos[0] != expected_tag:
            raise ValueError(f"esperaba campo {field_name} (0x{expected_tag:02X}), encontré 0x{pos[0] if pos else 0:02X}")
        pos = skip_tlv(pos)

    if not pos or pos[0] != 0x30:
        raise ValueError(f"esperaba SEQUENCE subjectPublicKeyInfo")

    length, bytes_read = decode_ber_length(pos, 1)
    if bytes_read == 0:
        raise ValueError("longitud inválida en subjectPublicKeyInfo")
    end = 1 + bytes_read + length
    if end > len(pos):
        raise ValueError("subjectPublicKeyInfo truncado")
    return pos[:end]
