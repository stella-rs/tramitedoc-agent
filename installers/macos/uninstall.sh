#!/bin/bash
# installers/macos/uninstall.sh (make uninstall/macos).

PLIST_PATH="$HOME/Library/LaunchAgents/pe.tramitedoc.agent.plist"
# Pre-rename service label, removed too.
LEGACY_PLIST="$HOME/Library/LaunchAgents/pe.gob.regionayacucho.tramitedoc.plist"
BINARY_DEST="/usr/local/bin/tramitedoc-agent"

echo "Deteniendo servicio..."
for p in "$PLIST_PATH" "$LEGACY_PLIST"; do
    launchctl unload "$p" 2>/dev/null
    rm -f "$p"
done

echo "Quitando la actualización automática..."
source "$(dirname "$0")/../update-task.sh"
remove_update_task

echo "Eliminando binario..."
sudo rm -f "$BINARY_DEST"

echo "Cerrando procesos..."
pkill -f "tramitedoc-agent" 2>/dev/null

echo "✓ Desinstalación completada. Las carpetas en 'Library/Application Support/tramitedoc' no se eliminaron."
