"""Optional dependency availability checks."""
from __future__ import annotations


def smartcard_available() -> bool:
    try:
        import smartcard  # noqa: F401
        return True
    except ImportError:
        return False


def pkcs11_available() -> bool:
    try:
        import pkcs11  # noqa: F401
        return True
    except ImportError:
        return False
