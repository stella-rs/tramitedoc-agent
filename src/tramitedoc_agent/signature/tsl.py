"""Download and parse the INDECOPI TSL (Lista de Servicios de Confianza).

Three-level trust check against CA certificates in the TSL:

  1. DER bytes of Subject Name  — exact, encoding-agnostic (primary)
  2. Lower-cased RFC 4514 string — exact string (fallback for edge cases)
  3. Organization (O=) attribute — handles legacy CAs whose Common Name changed
     but still belong to an INDECOPI-accredited Trust Service Provider
     (e.g. old "ECEP-RENIEC CA Class 3" shares O= with the modern
     "RENIEC Class III CA" listed in the TSL).

Results are cached in memory for 24 h. Fail-open on unavailability.
"""
from __future__ import annotations

import base64
import time
import xml.etree.ElementTree as ET
from threading import Lock
from typing import NamedTuple

from cryptography import x509 as cx509

from ..logger import get_logger

log = get_logger()

_CACHE_TTL_S: float = 86_400.0
_FETCH_TIMEOUT_S: float = 5.0  # falla rápido y deja pasar los certificados (fail-open)
# Algunas redes institucionales bloquean por firewall el acceso a iofe.indecopi.gob.pe
# (puertos 80/443), de forma permanente durante toda la sesión — no es un problema de
# red transitorio. Sin este caché negativo, cada list_certificates volvería a intentar
# la red y a esperar _FETCH_TIMEOUT_S de nuevo. Con él, tras un fallo se deja de
# reintentar por un rato y se responde fail-open al instante.
_FAILURE_RETRY_S: float = 300.0  # 5 min antes de reintentar la red tras un fallo

_lock: Lock = Lock()


class _TrustedIssuers(NamedTuple):
    der_set: frozenset[bytes]   # DER-encoded Subject Name (primary)
    str_set: frozenset[str]     # lower-cased RFC 4514 string (fallback 1)
    org_set: frozenset[str]     # lower-cased O= values (fallback 2 — legacy CAs)


_cache: dict[str, tuple[_TrustedIssuers, float]] = {}
_last_failure: dict[str, float] = {}


# ---------------------------------------------------------------------------
# Internal helpers
# ---------------------------------------------------------------------------

def _fetch_xml(url: str) -> bytes:
    import urllib.request
    from ..net import urlopen as https_urlopen
    req = urllib.request.Request(
        url, headers={"User-Agent": "tramitedoc-agent/1.0"}
    )
    with https_urlopen(req, timeout=_FETCH_TIMEOUT_S) as resp:
        return resp.read()


def _extract_ca_subjects(xml_bytes: bytes) -> _TrustedIssuers:
    root = ET.fromstring(xml_bytes)
    der_set: set[bytes] = set()
    str_set: set[str] = set()
    org_set: set[str] = set()

    for elem in root.iter():
        if not elem.tag.endswith("X509Certificate"):
            continue
        b64 = (elem.text or "").strip()
        if not b64:
            continue
        try:
            cert_der = base64.b64decode(b64)
            cert = cx509.load_der_x509_certificate(cert_der)

            # Level 1: exact DER bytes
            der_set.add(cert.subject.public_bytes())

            # Level 2: RFC 4514 string
            str_set.add(cert.subject.rfc4514_string().lower())

            # Level 3: O= organization (covers legacy sub-CAs with same TSP)
            try:
                org = cert.subject.get_attributes_for_oid(
                    cx509.NameOID.ORGANIZATION_NAME
                )[0].value.strip().lower()
                if org:
                    org_set.add(org)
            except (IndexError, Exception):
                pass
        except Exception:
            continue

    log.info(f"TSL: {len(der_set)} CAs, {len(org_set)} organizaciones de confianza extraídas")
    return _TrustedIssuers(frozenset(der_set), frozenset(str_set), frozenset(org_set))


# ---------------------------------------------------------------------------
# Public API
# ---------------------------------------------------------------------------

def get_trusted_issuers(tsl_url: str) -> _TrustedIssuers:
    now = time.monotonic()
    with _lock:
        entry = _cache.get(tsl_url)
        if entry and now - entry[1] < _CACHE_TTL_S:
            return entry[0]

        last_failure = _last_failure.get(tsl_url)
        if last_failure is not None and now - last_failure < _FAILURE_RETRY_S:
            # Fallo reciente (ej. red sin salida a INDECOPI): no reintentar la
            # red en cada llamada, responder de inmediato con lo que haya.
            return entry[0] if entry else _TrustedIssuers(frozenset(), frozenset(), frozenset())

    try:
        log.info(f"Descargando TSL desde: {tsl_url}")
        xml_bytes = _fetch_xml(tsl_url)
        issuers = _extract_ca_subjects(xml_bytes)
        with _lock:
            _cache[tsl_url] = (issuers, time.monotonic())
            _last_failure.pop(tsl_url, None)
        return issuers
    except Exception as exc:
        log.warning(f"No se pudo descargar la TSL ({exc}). Usando caché anterior si existe.")
        with _lock:
            _last_failure[tsl_url] = time.monotonic()
            entry = _cache.get(tsl_url)
            return entry[0] if entry else _TrustedIssuers(frozenset(), frozenset(), frozenset())


def is_issued_by_trusted_ca(cert: cx509.Certificate, tsl_url: str) -> bool:
    """Return True if *cert*'s Issuer belongs to an INDECOPI-accredited CA.

    Check order (most to least strict):
      1. Issuer Subject DER bytes matches a TSL CA Subject
      2. Issuer RFC 4514 string matches a TSL CA Subject string
      3. Issuer O= organization matches any TSL CA's O= (covers legacy CAs)

    Fail-open: returns True when tsl_url is empty or TSL is unavailable.
    """
    if not tsl_url:
        return True
    issuers = get_trusted_issuers(tsl_url)
    if not issuers.der_set and not issuers.str_set and not issuers.org_set:
        return True  # fail-open

    # Level 1: DER bytes
    try:
        if cert.issuer.public_bytes() in issuers.der_set:
            return True
    except Exception:
        pass

    # Level 2: RFC 4514 string
    try:
        if cert.issuer.rfc4514_string().lower() in issuers.str_set:
            return True
    except Exception:
        pass

    # Level 3: O= organization (e.g. old ECEP-RENIEC shares O= with modern RENIEC CAs)
    try:
        issuer_org = cert.issuer.get_attributes_for_oid(
            cx509.NameOID.ORGANIZATION_NAME
        )[0].value.strip().lower()
        if issuer_org and issuer_org in issuers.org_set:
            return True
    except (IndexError, Exception):
        pass

    return False
