"""Filtros compartidos entre los distintos almacenes de certificados
(Windows CAPI/CNG, macOS Keychain) — no aplica a DNIe (unix.py), que solo
enumera el único certificado de firma que trae la tarjeta, sin necesidad de
filtrar entre varios.
"""
from __future__ import annotations

from cryptography import x509 as cx509


def is_signature_cert(cert: cx509.Certificate) -> bool:
    """True si el certificado es apto para firma (no CA, con Key Usage o
    convención de nombre RENIEC compatible)."""
    # Reject CA certificates immediately (Basic Constraints: cA=True)
    try:
        bc = cert.extensions.get_extension_for_class(cx509.BasicConstraints).value
        if bc.ca:
            return False
    except cx509.ExtensionNotFound:
        pass
    except Exception:
        pass

    # Accept any cert with nonRepudiation (contentCommitment) or digitalSignature
    # Key Usage — covers RENIEC, Camerfirma, ONPE and all IOFE-accredited CAs
    try:
        ku = cert.extensions.get_extension_for_class(cx509.KeyUsage).value
        if ku.content_commitment or ku.digital_signature:
            return True
    except cx509.ExtensionNotFound:
        pass
    except Exception:
        pass

    # Fallback: RENIEC naming convention (certs without explicit Key Usage extension)
    try:
        cn = cert.subject.get_attributes_for_oid(cx509.NameOID.COMMON_NAME)[0].value.upper()
        if " HARD" in cn:
            return " FIR " in cn
        return " FAU " in cn or " SOFT" in cn
    except (IndexError, Exception):
        return False
