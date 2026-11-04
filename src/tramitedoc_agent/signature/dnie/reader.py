"""Read certificate bytes from DNIe via APDU commands.

Mirrors Go's internal/signature/dnie/read_v1.go + read_v2.go + cert.go.
"""
from __future__ import annotations

from .connect import CardConn
from ...logger import get_logger

log = get_logger()

_AID_GENERIC = [0xE8, 0x28, 0xBD, 0x08, 0x0F, 0xD2, 0x50, 0x47,
                0x65, 0x6E, 0x65, 0x72, 0x69, 0x63]


def _sw16(data: list[int], sw1: int, sw2: int) -> int:
    return (sw1 << 8) | sw2


def _transmit_check(card: CardConn, apdu: list[int], label: str) -> None:
    data, sw1, sw2 = card.transmit(apdu)
    sw = card.sw16(sw1, sw2)
    if sw != 0x9000:
        raise RuntimeError(f"{label} falló: SW={sw:04X}")


def _read_binary_blocks(card: CardConn) -> bytes:
    """READ BINARY loop — DNIe V1 style."""
    result = bytearray()
    offset = 0
    while True:
        apdu = [0x00, 0xB0, (offset >> 8) & 0xFF, offset & 0xFF, 0xFF]
        data, sw1, sw2 = card.transmit(apdu)
        sw = card.sw16(sw1, sw2)
        if sw == 0x6B00 or sw != 0x9000:
            break
        result.extend(data)
        offset += len(data)
        if len(data) < 255:
            break
    return bytes(result)


def _read_record_blocks(card: CardConn) -> bytes:
    """READ RECORD loop — DNIe V2 style (BER-TLV 0x54)."""
    result = bytearray()
    offset = 0
    while True:
        data_field = [0x54, 0x02, (offset >> 8) & 0xFF, offset & 0xFF]
        apdu = [0x00, 0xB1, 0x00, 0x00, len(data_field)] + data_field + [0xFF]
        data, sw1, sw2 = card.transmit(apdu)
        sw = card.sw16(sw1, sw2)
        if sw == 0x6B00 or len(data) < 4:
            break
        if len(data) < 5:
            break
        block = data[3 : len(data) - 1]
        result.extend(block)
        offset += len(block)
        if sw == 0x6282:
            break
    return bytes(result)


# ---------------------------------------------------------------------------
# Public API
# ---------------------------------------------------------------------------

def read_cert_v1(card: CardConn) -> bytes:
    _transmit_check(card, [0x00, 0xA4, 0x00, 0x00, 0x02, 0x3F, 0x00], "SELECT MF")
    _transmit_check(card, [0x00, 0xA4, 0x00, 0x00, 0x02, 0x50, 0x15], "SELECT DF")
    _transmit_check(card, [0x00, 0xA4, 0x00, 0x00, 0x02, 0x34, 0x02], "SELECT EF")
    return _read_binary_blocks(card)


def read_ca_cert_v1(card: CardConn) -> bytes:
    _transmit_check(card, [0x00, 0xA4, 0x00, 0x00, 0x02, 0x3F, 0x00], "SELECT MF")
    _transmit_check(card, [0x00, 0xA4, 0x00, 0x00, 0x02, 0x50, 0x15], "SELECT DF")
    _transmit_check(card, [0x00, 0xA4, 0x00, 0x00, 0x02, 0x34, 0x01], "SELECT EF 3401")
    return _read_binary_blocks(card)


def read_cert_v2(card: CardConn) -> bytes:
    select_aid = [0x00, 0xA4, 0x04, 0x00, len(_AID_GENERIC)] + _AID_GENERIC
    _transmit_check(card, select_aid, "SELECT AID Generic")
    _transmit_check(card, [0x00, 0xA4, 0x02, 0x04, 0x02, 0x00, 0x1D], "SELECT EF 001D")
    return _read_record_blocks(card)


def read_ca_cert_v2(card: CardConn) -> bytes:
    select_aid = [0x00, 0xA4, 0x04, 0x00, len(_AID_GENERIC)] + _AID_GENERIC
    _transmit_check(card, select_aid, "SELECT AID Generic")
    _transmit_check(card, [0x00, 0xA4, 0x02, 0x04, 0x02, 0x00, 0x1C], "SELECT EF 001C")
    return _read_record_blocks(card)
