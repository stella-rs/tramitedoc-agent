from __future__ import annotations

import hashlib
import secrets
from datetime import datetime, timezone
from typing import Optional

import asyncpg


def _hash(raw: str) -> str:
    return hashlib.sha256(raw.encode()).hexdigest()


def generate() -> tuple[str, str]:
    """Returns (raw_key, key_hash). Raw key has 'tda_' prefix for easy identification."""
    raw = "tda_" + secrets.token_hex(32)
    return raw, _hash(raw)


async def create(pool: asyncpg.Pool, name: str) -> str:
    """Create a new API key. Returns the raw key (shown only once)."""
    raw, key_hash = generate()
    await pool.execute(
        "INSERT INTO api_keys (name, key_hash) VALUES ($1, $2)",
        name,
        key_hash,
    )
    return raw


async def validate(pool: asyncpg.Pool, raw: str) -> Optional[dict]:
    """Validate a raw API key. Returns the key record if valid, None otherwise."""
    row = await pool.fetchrow(
        """
        SELECT id, name, is_active, check_domains, expires_at
        FROM api_keys
        WHERE key_hash = $1
        """,
        _hash(raw),
    )
    if not row:
        return None
    if not row["is_active"]:
        return None
    if row["expires_at"] and row["expires_at"] < datetime.now(tz=timezone.utc):
        return None
    await pool.execute(
        "UPDATE api_keys SET last_used_at = NOW() WHERE id = $1",
        row["id"],
    )
    return dict(row)


async def is_domain_allowed(
    pool: asyncpg.Pool, api_key_id: str, domain: str
) -> bool:
    """Check if a domain is allowed for a key (or globally, where api_key_id IS NULL)."""
    row = await pool.fetchrow(
        """
        SELECT 1 FROM allowed_domains
        WHERE (api_key_id = $1 OR api_key_id IS NULL)
          AND domain = $2
        LIMIT 1
        """,
        api_key_id,
        domain,
    )
    return row is not None


async def list_all(pool: asyncpg.Pool) -> list[dict]:
    rows = await pool.fetch(
        "SELECT id, name, is_active, check_domains, created_at, last_used_at, expires_at FROM api_keys ORDER BY created_at DESC"
    )
    return [dict(r) for r in rows]
