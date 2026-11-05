#!/usr/bin/env bash
# Genera el manifiesto de una versión con el formato de latest.json (el que
# leen scripts/install.sh y tramitedoc-gui/scripts/fetch-agent.ps1):
#
#   scripts/release/manifest.sh VERSION PUBLIC_URL [FECHA] > manifest.json
#
# Los nombres de archivo son los de siempre, así que sirve también para las
# versiones Python (1.x) al hacer rollback.
set -euo pipefail

VERSION="${1:?uso: manifest.sh VERSION PUBLIC_URL [FECHA]}"
URL="${2:?falta PUBLIC_URL}"
DATE="${3:-$(date -u +%Y-%m-%d)}"
VERSION="${VERSION#v}"
URL="${URL%/}"

cat <<JSON
{
  "version": "$VERSION",
  "release_date": "$DATE",
  "downloads": {
    "windows": "$URL/v$VERSION/tramitedoc-agent-windows-setup.exe",
    "linux_amd64": "$URL/v$VERSION/tramitedoc-agent-linux-amd64",
    "linux_arm64": "$URL/v$VERSION/tramitedoc-agent-linux-arm64",
    "darwin_amd64": "$URL/v$VERSION/tramitedoc-agent-darwin-amd64",
    "darwin_arm64": "$URL/v$VERSION/tramitedoc-agent-darwin-arm64"
  }
}
JSON
