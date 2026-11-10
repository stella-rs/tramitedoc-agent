#!/bin/bash
# installers/macos/uninstall.sh (make uninstall/macos).

PLIST_PATH="$HOME/Library/LaunchAgents/pe.gob.regionayacucho.tramitedoc.plist"
BINARY_DEST="/usr/local/bin/tramitedoc-agent"

echo "Deteniendo servicio..."
launchctl unload "$PLIST_PATH" 2>/dev/null
rm -f "$PLIST_PATH"

echo "Eliminando binario..."
sudo rm -f "$BINARY_DEST"

echo "Cerrando procesos..."
pkill -f "tramitedoc-agent" 2>/dev/null

echo "✓ Desinstalación completada. Las carpetas en 'Library/Application Support/tramitedoc' no se eliminaron."
