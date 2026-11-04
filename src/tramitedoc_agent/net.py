"""Shared HTTPS helpers: SSL context that doesn't depend solely on the OS trust store.

Windows only trusts new CA roots after syncing them via Windows Update's
Automatic Root Certificate Update mechanism. On machines with restricted
internet access or that policy disabled (common on government networks),
that sync never happens, so a freshly-rotated server certificate (e.g. a
Let's Encrypt renewal issued under a brand-new cross-signed root) fails
verification with CERTIFICATE_VERIFY_FAILED even though the chain itself
is valid. Merging certifi's actively-maintained bundle into the context
removes that dependency.
"""
from __future__ import annotations

import ssl
import urllib.request
from functools import lru_cache

import certifi


@lru_cache(maxsize=1)
def ssl_context() -> ssl.SSLContext:
    ctx = ssl.create_default_context(cafile=certifi.where())
    try:
        ctx.load_default_certs()
    except Exception:
        pass
    return ctx


def urlopen(req: urllib.request.Request | str, timeout: float):
    return urllib.request.urlopen(req, timeout=timeout, context=ssl_context())
