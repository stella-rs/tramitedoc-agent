"""PC/SC smartcard connection.

Mirrors Go's internal/signature/dnie/connect.go (Unix) and connect_windows.go.
Uses the pyscard library for cross-platform PC/SC access.
"""
from __future__ import annotations

from ..._compat import smartcard_available

if smartcard_available():
    from smartcard.System import readers as list_readers
    from smartcard.CardConnection import CardConnection as _CardConnection
    from smartcard.ExclusiveConnectCardConnection import ExclusiveConnectCardConnection
    from smartcard.Exceptions import CardConnectionException, NoCardException


class CardConn:
    """Wraps a pyscard card connection with transmit helpers."""

    def __init__(self, connection) -> None:
        self._conn = connection

    def transmit(self, apdu: list[int]) -> tuple[list[int], int, int]:
        """Return (data, SW1, SW2)."""
        data, sw1, sw2 = self._conn.transmit(apdu)
        return data, sw1, sw2

    def sw16(self, sw1: int, sw2: int) -> int:
        return (sw1 << 8) | sw2

    def close(self) -> None:
        try:
            self._conn.disconnect()
        except Exception:
            pass

    def __enter__(self) -> "CardConn":
        return self

    def __exit__(self, *_) -> None:
        self.close()

    def get_atr(self) -> bytes:
        return bytes(self._conn.getATR())


def open_card() -> CardConn:
    """Open a connection to the first available smartcard reader."""
    if not smartcard_available():
        raise RuntimeError("pyscard no está instalado. Instálalo con: uv add pyscard")

    available = list_readers()
    if not available:
        raise RuntimeError("No se detectó ningún lector de tarjetas")

    reader = available[0]
    # Conexión exclusiva (SCARD_SHARE_EXCLUSIVE), no compartida: en macOS el
    # propio sistema (identityservicesd / ctkd) sondea periódicamente lectores
    # de tarjetas conectados para detectar identidades PIV/CAC, incluso sin
    # ninguna app de terceros corriendo. Con una conexión compartida, ese
    # sondeo puede intercalar un APDU entre nuestro VERIFY PIN y el MSE SET
    # siguiente, invalidando el estado de seguridad recién autenticado en la
    # tarjeta — el síntoma es "MSE SET V2/V3 falló: 6F00" (error genérico sin
    # diagnóstico preciso) justo después de un VERIFY PIN exitoso.
    connection = ExclusiveConnectCardConnection(reader.createConnection())
    try:
        connection.connect()
    except Exception as e:
        raise RuntimeError(f"Error conectando con la tarjeta: {e}") from e

    return CardConn(connection)
