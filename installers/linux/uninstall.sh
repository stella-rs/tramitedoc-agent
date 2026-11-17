#!/bin/bash
# installers/linux/uninstall.sh (make uninstall/linux).

SERVICE_PATH="$HOME/.config/systemd/user/tramitedoc.service"
BINARY_DEST="/usr/local/bin/tramitedoc-agent"

echo "Deteniendo servicio de systemd..."
systemctl --user stop tramitedoc 2>/dev/null
systemctl --user disable tramitedoc 2>/dev/null
rm -f "$SERVICE_PATH"
systemctl --user daemon-reload

echo "Quitando la actualización automática..."
source "$(dirname "$0")/../update-task.sh"
remove_update_task

echo "Eliminando binario..."
sudo rm -f "$BINARY_DEST"

echo "Cerrando procesos..."
pkill -f "tramitedoc-agent" 2>/dev/null

echo "✓ Desinstalación completada. Las carpetas en '~/.config/tramitedoc' no se eliminaron."
