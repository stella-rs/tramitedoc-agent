#!/bin/sh
set -e

echo "Ejecutando migraciones..."
/app/.venv/bin/tramitedoc-agent migrate

echo "Iniciando servidor..."
exec /app/.venv/bin/tramitedoc-agent api
