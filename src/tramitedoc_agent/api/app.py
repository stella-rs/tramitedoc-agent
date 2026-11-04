from __future__ import annotations

from contextlib import asynccontextmanager

from fastapi import FastAPI

from ..config import Config
from ..db.connection import close_pool, init_pool
from ..logger import get_logger
from .routes import admin, health, sign

log = get_logger()


def create_app(cfg: Config) -> FastAPI:
    @asynccontextmanager
    async def lifespan(app: FastAPI):
        log.info("Conectando a base de datos...")
        await init_pool(cfg.database_url)
        log.info("Pool de base de datos inicializado")
        yield
        await close_pool()
        log.info("Pool de base de datos cerrado")

    app = FastAPI(
        title="Tramitedoc Signing API",
        version="1.0.1",
        lifespan=lifespan,
    )
    app.state.config = cfg

    app.include_router(health.router, prefix="/api")
    app.include_router(sign.router, prefix="/api")
    app.include_router(admin.router, prefix="/api/admin")

    return app
