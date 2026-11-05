#!/usr/bin/env bash
# Prints a version manifest in latest.json format (read by install.sh and tramitedoc-gui fetch-agent.ps1); usage: manifest.sh VERSION PUBLIC_URL [DATE]; works for 1.x rollbacks too.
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
