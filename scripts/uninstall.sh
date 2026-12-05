#!/bin/sh
# Uninstalls the Tramitedoc signing agent on macOS or Linux:
#
#   curl -fsSL https://sign.stella.org.pe/uninstall.sh | sh
#
# Stops the agent and removes the program, its start at login and the automatic updates. Each user's
# configuration, signature log and documents are kept; the script says where they are.
# POSIX sh, so `| sh` and `| bash` both work. NO_COLOR turns colors off.
set -eu

base="${TRAMITEDOC_URL:-https://sign.stella.org.pe}"
base="${base%/}"
bin=/usr/local/bin/tramitedoc-agent

if [ -t 1 ] && [ -z "${NO_COLOR:-}" ] && [ "${TERM:-}" != dumb ]; then
  b=$(printf '\033[1m') d=$(printf '\033[2m') r=$(printf '\033[0m')
  red=$(printf '\033[31m') green=$(printf '\033[32m') cyan=$(printf '\033[36m')
else
  b= d= r= red= green= cyan=
fi
step() { printf '%s==>%s %s%s%s\n' "$cyan" "$r" "$b" "$*" "$r"; }
ok() { printf '%s✓%s %s\n' "$green" "$r" "$*"; }
note() { printf '  %s%s%s\n' "$d" "$*" "$r"; }
fail() { printf '%s✗ error:%s %s\n' "$red" "$r" "$*" >&2; exit 1; }

case "$(uname -s)" in
  Darwin)
    os=darwin
    plist="$HOME/Library/LaunchAgents/pe.tramitedoc.agent.plist"
    legacy="$HOME/Library/LaunchAgents/pe.gob.regionayacucho.tramitedoc.plist"
    daemon=/Library/LaunchDaemons/pe.tramitedoc.update.plist
    # One path per line (macOS paths have spaces).
    installed="$bin
$plist
$legacy
$daemon"
    data="$HOME/Library/Application Support/tramitedoc
$HOME/Library/Logs/tramitedoc"
    ;;
  Linux)
    os=linux
    unit="$HOME/.config/systemd/user/tramitedoc.service"
    installed="$bin
$unit
/etc/systemd/system/tramitedoc-update.timer"
    data="$HOME/.config/tramitedoc"
    ;;
  *) fail "unsupported system: $(uname -s) (on Windows use Apps & features)" ;;
esac

found=$(printf '%s\n' "$installed" | while IFS= read -r f; do [ ! -e "$f" ] || echo 1; done)
if [ -z "$found" ]; then
  ok "The Tramitedoc signing agent is not installed"
  printf '\n  %sInstall:%s curl -fsSL %s/install.sh | sh\n\n' "$d" "$r" "$base"
  exit 0
fi

step "Uninstalling the Tramitedoc signing agent"
if [ "$(id -u)" -eq 0 ]; then
  sudo() { "$@"; }
else
  note "Removing it needs administrator rights."
  command sudo -p "  Password for $(id -un): " -v || fail "administrator rights are required"
fi

if [ "$os" = darwin ]; then
  for p in "$plist" "$legacy"; do
    launchctl unload "$p" 2>/dev/null || true
    rm -f "$p"
  done
  sudo launchctl bootout system "$daemon" 2>/dev/null || true
  sudo rm -f "$daemon"
else
  systemctl --user disable --now tramitedoc.service >/dev/null 2>&1 || true
  rm -f "$unit"
  systemctl --user daemon-reload 2>/dev/null || true
  sudo systemctl disable --now tramitedoc-update.timer >/dev/null 2>&1 || true
  sudo rm -f /etc/systemd/system/tramitedoc-update.service /etc/systemd/system/tramitedoc-update.timer
  sudo systemctl daemon-reload 2>/dev/null || true
fi
sudo pkill -x tramitedoc-agent 2>/dev/null || sudo pkill -f "$bin" 2>/dev/null || true
sudo rm -f "$bin"
ok "Stopped and removed, including its start at login and automatic updates"

printf '%s\n' "$data" | while IFS= read -r f; do
  [ ! -d "$f" ] || note "Kept your settings and signature log in $f (delete it if you no longer need it)"
done
[ ! -d "$HOME/Documents/TDOCUMENTOS" ] || note "Kept your documents in $HOME/Documents/TDOCUMENTOS"
printf '\n  %sInstall again:%s curl -fsSL %s/install.sh | sh\n\n' "$d" "$r" "$base"
