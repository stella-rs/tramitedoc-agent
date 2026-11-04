from __future__ import annotations

import json
from functools import lru_cache

import jwt
from jwt import PyJWKClient
from fastapi import HTTPException, Request, Security
from fastapi.security import HTTPAuthorizationCredentials, HTTPBearer

from .db.api_keys import validate
from .db.connection import get_pool
from .logger import get_logger
from .net import ssl_context, urlopen as https_urlopen

log = get_logger()
_bearer = HTTPBearer()


# ---------------------------------------------------------------------------
# API key auth (para endpoints de firma — SGD backend)
# ---------------------------------------------------------------------------

async def require_api_key(
    credentials: HTTPAuthorizationCredentials = Security(_bearer),
) -> dict:
    pool = await get_pool()
    key = await validate(pool, credentials.credentials)
    if not key:
        raise HTTPException(status_code=401, detail="API key inválida o inactiva")
    return key


# ---------------------------------------------------------------------------
# Zitadel JWT auth (solo para rutas admin)
# ---------------------------------------------------------------------------

@lru_cache(maxsize=4)
def _get_jwks_uri(issuer: str) -> str:
    url = f"{issuer.rstrip('/')}/.well-known/openid-configuration"
    log.info(f"Fetching OIDC config desde {url}")
    with https_urlopen(url, timeout=10) as r:
        return json.load(r)["jwks_uri"]


@lru_cache(maxsize=4)
def _get_jwks_client(jwks_uri: str) -> PyJWKClient:
    return PyJWKClient(jwks_uri, cache_keys=True, lifespan=3600, ssl_context=ssl_context())


def _validate_jwt(token: str, issuer: str, audience: str | None) -> dict:
    jwks_uri = _get_jwks_uri(issuer)
    client = _get_jwks_client(jwks_uri)
    signing_key = client.get_signing_key_from_jwt(token)

    options = {"verify_aud": bool(audience)}
    kwargs: dict = {
        "algorithms": ["RS256", "ES256", "RS384", "ES384"],
        "issuer": issuer,
        "options": options,
    }
    if audience:
        kwargs["audience"] = audience

    return jwt.decode(token, signing_key.key, **kwargs)


def _has_admin_role(claims: dict, project_id: str) -> bool:
    """Verifica rol 'admin' en el proyecto Zitadel (igual que file-service)."""
    role_claim = f"urn:zitadel:iam:org:project:{project_id}:roles"
    roles = claims.get(role_claim, {})
    return "admin" in roles


async def require_admin(
    credentials: HTTPAuthorizationCredentials = Security(_bearer),
    request: Request = None,
) -> dict:
    cfg = request.app.state.config

    if not cfg.zitadel_issuer:
        raise HTTPException(status_code=500, detail="ZITADEL_ISSUER no configurado")

    try:
        claims = _validate_jwt(
            credentials.credentials,
            cfg.zitadel_issuer,
            cfg.zitadel_client_id or None,
        )
    except jwt.ExpiredSignatureError:
        raise HTTPException(status_code=401, detail="Token expirado")
    except jwt.InvalidTokenError as e:
        raise HTTPException(status_code=401, detail=f"Token inválido: {e}")
    except Exception as e:
        log.error(f"Error validando token Zitadel: {e}")
        raise HTTPException(status_code=401, detail="No autorizado")

    if cfg.zitadel_project_id and not _has_admin_role(claims, cfg.zitadel_project_id):
        raise HTTPException(status_code=403, detail="Se requiere rol admin")

    return claims
