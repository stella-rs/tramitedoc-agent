"""Sign a hash using DNIe APDU commands.

Mirrors Go's internal/signature/dnie/sign.go + sign_v1.go + sign_v2.go + sign_v3.go + sign_windows.go.
"""
from __future__ import annotations

import binascii
from .connect import CardConn, open_card
from .version import DnieVersion, detect_version
from ...logger import get_logger

log = get_logger()

# DigestInfo prefixes (PKCS#1 v1.5)
_PREFIX_SHA256 = bytes([
    0x30, 0x31, 0x30, 0x0D, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01,
    0x65, 0x03, 0x04, 0x02, 0x01, 0x05, 0x00, 0x04, 0x20,
])
_PREFIX_SHA384 = bytes([
    0x30, 0x41, 0x30, 0x0D, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01,
    0x65, 0x03, 0x04, 0x02, 0x02, 0x05, 0x00, 0x04, 0x30,
])
_PREFIX_SHA512 = bytes([
    0x30, 0x51, 0x30, 0x0D, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01,
    0x65, 0x03, 0x04, 0x02, 0x03, 0x05, 0x00, 0x04, 0x40,
])

# AID para DNIe Perú (IAS Classic)
_AID_PERU_IAS = [0xE8, 0x28, 0xBD, 0x08, 0x0F, 0xD2, 0x50, 0x47, 0x65, 0x6E, 0x65, 0x72, 0x69, 0x63]


def _wrap_digest_info(digest: bytes, algorithm: str) -> bytes:
    algo = algorithm.upper().replace("-", "")
    if algo == "SHA384":
        prefix = _PREFIX_SHA384
    elif algo == "SHA512":
        prefix = _PREFIX_SHA512
    else:
        prefix = _PREFIX_SHA256
    return prefix + digest


def _select_aid(card: CardConn, aid: list[int]) -> None:
    """Selecciona una aplicación (AID) en la tarjeta."""
    apdu = [0x00, 0xA4, 0x04, 0x00, len(aid)] + aid
    data, sw1, sw2 = card.transmit(apdu)
    sw = card.sw16(sw1, sw2)
    if sw != 0x9000:
        log.debug(f"Selección de AID falló: {sw:04X}")


def _verify_pin(card: CardConn, pin: str, p2: int) -> None:
    if p2 == 0x04:
        # V1: PIN padded to 8 bytes with 0xFF
        pin_bytes = bytearray(8)
        for i in range(8):
            pin_bytes[i] = 0xFF
        for i, c in enumerate(pin[:8]):
            pin_bytes[i] = ord(c)
    else:
        # V2/V3: Raw UTF-8 bytes (matches Go's []byte(pin))
        pin_bytes = pin.encode("utf-8")

    apdu = [0x00, 0x20, 0x00, p2, len(pin_bytes)] + list(pin_bytes)
    data, sw1, sw2 = card.transmit(apdu)
    sw = card.sw16(sw1, sw2)
    if sw == 0x9000:
        return
    if sw == 0x6983:
        raise RuntimeError("Tarjeta bloqueada")
    if sw >= 0x63C0:
        raise RuntimeError(f"PIN incorrecto, intentos restantes: {sw & 0x000F}")
    raise RuntimeError(f"PIN VERIFY falló: {sw:04X}")


def _compute_signature(card: CardConn, digest: bytes, algorithm: str) -> bytes:
    digest_info = _wrap_digest_info(digest, algorithm)
    apdu = [0x00, 0x2A, 0x9E, 0x9A, len(digest_info)] + list(digest_info)
    try:
        data, sw1, sw2 = card.transmit(apdu)
    except Exception as e:
        raise RuntimeError(f"Token desconectado durante la firma: {e}") from e
    sw = card.sw16(sw1, sw2)
    if sw != 0x9000:
        raise RuntimeError(f"PSO:CDS falló: {sw:04X}")
    return bytes(data)


def _mse_set(card: CardConn, mse_data: list[int], version_label: str) -> None:
    """MSE SET (Manage Security Environment) para preparar la firma.

    P2=0xB6 (plantilla "Firma Digital", DST) es lo que exige el estándar
    ISO 7816-8 y lo que aceptan la mayoría de lotes de DNIe — pero se ha visto
    al menos un lote (personalización de RENIEC) que rechaza B6 con un 6F00
    genérico para *cualquier* combinación de clave/algoritmo, y solo acepta
    P2=0xA4 (plantilla "Autenticación", AT) con esos mismos datos. Se intenta
    B6 primero (no romper los lotes que sí lo siguen) y A4 como respaldo.
    """
    for p2, label in ((0xB6, "DST"), (0xA4, "AT")):
        apdu = [0x00, 0x22, 0x41, p2, len(mse_data)] + mse_data
        _, sw1, sw2 = card.transmit(apdu)
        if card.sw16(sw1, sw2) == 0x9000:
            if p2 == 0xA4:
                log.info(f"MSE SET {version_label}: la tarjeta requirió plantilla AT (0xA4) en vez de DST (0xB6)")
            return
    raise RuntimeError(f"MSE SET {version_label} falló: {card.sw16(sw1, sw2):04X}")


def _sign_v1(card: CardConn, pin: str, digest: bytes) -> bytes:
    # Seleccionar Master File para V1
    card.transmit([0x00, 0xA4, 0x00, 0x00, 0x02, 0x3F, 0x00])
    _verify_pin(card, pin, 0x04)
    _mse_set(card, [0x80, 0x01, 0x11, 0x84, 0x01, 0x02], "V1")
    return _compute_signature(card, digest, "SHA256")


def _sign_v2(card: CardConn, pin: str, digest: bytes) -> bytes:
    # Seleccionar AID de Perú antes de verificar PIN
    _select_aid(card, _AID_PERU_IAS)
    _verify_pin(card, pin, 0x81)
    _mse_set(card, [0x80, 0x01, 0x8A, 0x84, 0x01, 0x81], "V2")
    return _compute_signature(card, digest, "SHA256")


def _sign_v3(card: CardConn, pin: str, digest: bytes) -> bytes:
    # Seleccionar AID de Perú antes de verificar PIN
    _select_aid(card, _AID_PERU_IAS)
    _verify_pin(card, pin, 0x81)
    _mse_set(card, [0x80, 0x01, 0x8A, 0x84, 0x01, 0x81], "V3")
    return _compute_signature(card, digest, "SHA256")


def sign_hash_native(pin: str, digest: bytes) -> bytes:
    """Open card, detect version and sign the pre-computed hash."""
    try:
        with open_card() as card:
            version = detect_version(card)

            if version == DnieVersion.V1:
                return _sign_v1(card, pin, digest)
            if version == DnieVersion.V2:
                return _sign_v2(card, pin, digest)
            if version == DnieVersion.V3:
                return _sign_v3(card, pin, digest)

            raise RuntimeError(f"Versión DNIe no soportada para firma: {version.name}")
    except RuntimeError:
        raise
    except Exception as e:
        raise RuntimeError(f"Error de comunicación con la tarjeta: {e}") from e
