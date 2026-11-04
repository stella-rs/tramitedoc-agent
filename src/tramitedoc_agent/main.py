"""Entry point: WebSocket agent or REST API server, plus CLI utilities."""
from __future__ import annotations

import argparse
import asyncio
import platform
import sys

from tramitedoc_agent.config import Config, get_config_path, get_log_path, VERSION
from tramitedoc_agent.logger import init as init_logging, get_logger

# Mantiene vivo el handle del mutex de Windows durante toda la vida del
# proceso (el kernel libera el mutex cuando el proceso termina).
_singleton_mutex = None


def _acquire_single_instance_lock() -> bool:
    """Evita procesos duplicados dentro de la misma sesion de usuario.

    En Windows el agente se lanza via Task Scheduler con multiples triggers
    (logon, cambio rapido de usuario, desbloqueo de sesion) para soportar
    ambos escenarios de cambio de usuario. Si dos triggers disparan casi al
    mismo tiempo para la misma sesion, este mutex evita una segunda copia.
    El mutex sin prefijo vive en el namespace de sesion de Windows, asi que
    dos usuarios distintos (dos sesiones) nunca compiten entre si.
    """
    if platform.system() != "Windows":
        return True
    import ctypes

    global _singleton_mutex
    ERROR_ALREADY_EXISTS = 183
    _singleton_mutex = ctypes.windll.kernel32.CreateMutexW(None, False, "TramitedocAgentSingleton")
    return ctypes.GetLastError() != ERROR_ALREADY_EXISTS


# ---------------------------------------------------------------------------
# WebSocket agent (original mode)
# ---------------------------------------------------------------------------

def _setup_scheduler(cfg: Config):
    try:
        from apscheduler.schedulers.asyncio import AsyncIOScheduler

        hour_str, minute_str = cfg.temp_cleanup_hour.split(":")
        scheduler = AsyncIOScheduler()
        scheduler.add_job(
            lambda: __import__("tramitedoc_agent.filesystem", fromlist=["cleanup_temp"]).cleanup_temp(cfg.documents_path),
            "cron",
            hour=int(hour_str),
            minute=int(minute_str),
            id="temp_cleanup",
        )
        return scheduler
    except Exception as e:
        get_logger().warning(f"No se pudo configurar el scheduler: {e}")
        return None


async def _serve_websocket() -> None:
    from tramitedoc_agent.filesystem import initialize_folders, cleanup_temp
    from tramitedoc_agent.launcher import init_sign_apps

    log = get_logger()

    config_path = get_config_path()
    try:
        cfg = Config.load(config_path)
    except FileNotFoundError:
        cfg = Config()
        try:
            cfg.save(config_path)
        except Exception as e:
            print(f"No se pudo guardar config: {e}")
    except Exception as e:
        print(f"Error leyendo config ({e}). Usando valores por defecto.")
        cfg = Config()

    log_path = get_log_path()
    init_logging(log_path, cfg.log_level)
    log = get_logger()

    log.info(f"Iniciando Tramitedoc Agent v{VERSION}")
    log.info(f"Ruta de documentos: {cfg.documents_path}")

    try:
        initialize_folders(cfg.documents_path)
    except Exception as e:
        log.error(f"Error inicializando carpetas: {e}")
        sys.exit(1)

    init_sign_apps()

    async def _initial_cleanup():
        await asyncio.sleep(5)
        try:
            cleanup_temp(cfg.documents_path)
        except Exception as e:
            log.error(f"Error en limpieza inicial: {e}")

    asyncio.create_task(_initial_cleanup())

    scheduler = _setup_scheduler(cfg)
    if scheduler:
        scheduler.start()
        log.info(f"Limpieza TEMP programada para las {cfg.temp_cleanup_hour} diariamente")

    from tramitedoc_agent.server import serve
    try:
        await serve(cfg)
    finally:
        if scheduler:
            scheduler.shutdown(wait=False)
        log.info("Agente detenido")


# ---------------------------------------------------------------------------
# REST API mode
# ---------------------------------------------------------------------------

async def _serve_api() -> None:
    try:
        from dotenv import load_dotenv
        load_dotenv()
    except ImportError:
        pass

    cfg = Config.from_env()

    log_path = get_log_path()
    init_logging(log_path, cfg.log_level)
    log = get_logger()

    if not cfg.database_url:
        log.error("DATABASE_URL es requerido para modo API")
        sys.exit(1)

    log.info(f"Iniciando Tramitedoc API v{VERSION} en puerto {cfg.api_port}")

    from tramitedoc_agent.api.app import create_app
    import uvicorn

    app = create_app(cfg)
    config = uvicorn.Config(
        app,
        host="0.0.0.0",
        port=cfg.api_port,
        log_config=None,
    )
    server = uvicorn.Server(config)
    await server.serve()


# ---------------------------------------------------------------------------
# CLI: create-key
# ---------------------------------------------------------------------------

async def _create_key(name: str) -> None:
    try:
        from dotenv import load_dotenv
        load_dotenv()
    except ImportError:
        pass
    cfg = Config.from_env()

    if not cfg.database_url:
        print("Error: DATABASE_URL es requerido")
        sys.exit(1)

    from tramitedoc_agent.db.connection import init_pool, close_pool
    from tramitedoc_agent.db.api_keys import create

    pool = await init_pool(cfg.database_url)
    try:
        raw_key = await create(pool, name)
        print(f"\nAPI Key creada para '{name}':")
        print(f"  {raw_key}")
        print("\nGuarda esta clave en un lugar seguro, no podrás verla de nuevo.\n")
    finally:
        await close_pool()


# ---------------------------------------------------------------------------
# CLI: migrate
# ---------------------------------------------------------------------------

async def _migrate() -> None:
    try:
        from dotenv import load_dotenv
        load_dotenv()
    except ImportError:
        pass
    cfg = Config.from_env()

    if not cfg.database_url:
        print("Error: DATABASE_URL es requerido")
        sys.exit(1)

    from pathlib import Path
    from tramitedoc_agent.db.connection import init_pool, close_pool

    migrations_dir = Path(__file__).parent / "db" / "migrations"
    migration_files = sorted(migrations_dir.glob("*.sql"))

    if not migration_files:
        print("No se encontraron archivos de migración.")
        return

    pool = await init_pool(cfg.database_url)
    try:
        for path in migration_files:
            sql = path.read_text(encoding="utf-8")
            await pool.execute(sql)
            print(f"✓ {path.name}")
        print("Migraciones completadas.")
    finally:
        await close_pool()


# ---------------------------------------------------------------------------
# CLI: list-keys
# ---------------------------------------------------------------------------

async def _list_keys() -> None:
    try:
        from dotenv import load_dotenv
        load_dotenv()
    except ImportError:
        pass
    cfg = Config.from_env()

    if not cfg.database_url:
        print("Error: DATABASE_URL es requerido")
        sys.exit(1)

    from tramitedoc_agent.db.connection import init_pool, close_pool
    from tramitedoc_agent.db.api_keys import list_all

    pool = await init_pool(cfg.database_url)
    try:
        keys = await list_all(pool)
        if not keys:
            print("No hay API keys registradas.")
            return
        print(f"\n{'ID':<38} {'Nombre':<25} {'Activa':<8} {'Último uso'}")
        print("-" * 90)
        for k in keys:
            last = k["last_used_at"].strftime("%Y-%m-%d %H:%M") if k["last_used_at"] else "nunca"
            print(f"{str(k['id']):<38} {k['name']:<25} {'sí' if k['is_active'] else 'no':<8} {last}")
        print()
    finally:
        await close_pool()


# ---------------------------------------------------------------------------
# Entry point
# ---------------------------------------------------------------------------

def run() -> None:
    parser = argparse.ArgumentParser(prog="tramitedoc-agent")
    sub = parser.add_subparsers(dest="command")

    sub.add_parser("serve", help="Servidor WebSocket local (por defecto)")
    sub.add_parser("api", help="API REST con PostgreSQL")
    sub.add_parser("migrate", help="Ejecutar migraciones de base de datos")

    ck = sub.add_parser("create-key", help="Crear una API key")
    ck.add_argument("--name", required=True, help="Nombre descriptivo de la key")

    sub.add_parser("list-keys", help="Listar API keys registradas")

    args = parser.parse_args()

    try:
        if args.command == "api":
            asyncio.run(_serve_api())
        elif args.command == "migrate":
            asyncio.run(_migrate())
        elif args.command == "create-key":
            asyncio.run(_create_key(args.name))
        elif args.command == "list-keys":
            asyncio.run(_list_keys())
        else:
            if not _acquire_single_instance_lock():
                print("Tramitedoc Agent ya esta en ejecucion en esta sesion.")
                sys.exit(0)
            try:
                asyncio.run(_serve_websocket())
            except OSError as e:
                # El puerto sigue ocupado tras agotar los reintentos de
                # _bind_with_retry (server.py), casi siempre porque otra
                # instancia (de otra sesion, o la version anterior durante
                # una actualizacion) todavia lo tiene abierto. Es un estado
                # esperado con MultipleInstancesPolicy=Parallel (ver
                # installer.iss), no un fallo que deba interrumpir al
                # usuario con un dialogo de excepcion: se cierra en silencio.
                get_logger().warning(
                    f"No se pudo iniciar el servidor WebSocket ({e}); "
                    "probablemente otra instancia ya esta escuchando en el puerto. Cerrando."
                )
                sys.exit(0)
    except KeyboardInterrupt:
        get_logger().info("Señal de interrupción recibida")
        sys.exit(0)


if __name__ == "__main__":
    run()
