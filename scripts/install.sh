#!/bin/sh
# Installs the latest Tramitedoc signing agent on macOS or Linux:
#
#   curl -fsSL https://sign.stella.org.pe/install.sh | sh
#
# Downloads the binary listed in <channel>.json, checks its SHA-256 against the version's SHA256SUMS,
# installs it in /usr/local/bin and starts it at every login (LaunchAgent / systemd user unit).
# A file downloaded by curl carries no quarantine flag, so macOS shows no Gatekeeper warning.
# POSIX sh, so `| sh` and `| bash` both work.
#
#   TRAMITEDOC_CHANNEL=beta   newest version including pre-releases (default: latest):
#                             curl -fsSL https://sign.stella.org.pe/install.sh | TRAMITEDOC_CHANNEL=beta sh
#   ORIGINS, APIS, CONFIRM=0|1, CONTACT, AUTOUPDATE=0|1   machine policy (policy.json); any page may use
#                             the agent unless ORIGINS restricts it, e.g. ORIGINS="https://*.example.gob.pe"
#   TRAMITEDOC_URL            download server; NO_COLOR turns colors off
set -eu

base="${TRAMITEDOC_URL:-https://sign.stella.org.pe}"
base="${base%/}"
channel="${TRAMITEDOC_CHANNEL:-latest}"
install_dir=/usr/local/bin
bin="$install_dir/tramitedoc-agent"
port=8765

# Colors and the progress bar only on a terminal.
if [ -t 1 ] && [ -z "${NO_COLOR:-}" ] && [ "${TERM:-}" != dumb ]; then
  tty=1 b=$(printf '\033[1m') d=$(printf '\033[2m') r=$(printf '\033[0m')
  red=$(printf '\033[31m') green=$(printf '\033[32m') yellow=$(printf '\033[33m') cyan=$(printf '\033[36m')
else
  tty= b= d= r= red= green= yellow= cyan=
fi
step() { printf '%s==>%s %s%s%s\n' "$cyan" "$r" "$b" "$*" "$r"; }
ok() { printf '%s✓%s %s\n' "$green" "$r" "$*"; }
warn() { printf '%s!%s %s\n' "$yellow" "$r" "$*"; }
note() { printf '  %s%s%s\n' "$d" "$*" "$r"; }
fail() { printf '%s✗ error:%s %s\n' "$red" "$r" "$*" >&2; exit 1; }
need() { command -v "$1" >/dev/null 2>&1 || fail "missing command: $1"; }

case "$channel" in
  latest) channel_label= ;;
  beta) channel_label=" (beta channel)" ;;
  *) fail "TRAMITEDOC_CHANNEL must be latest or beta, not $channel" ;;
esac

need curl
case "$(uname -m)" in
  x86_64) arch=amd64 ;;
  aarch64 | arm64) arch=arm64 ;;
  *) fail "unsupported architecture: $(uname -m)" ;;
esac
case "$(uname -s)" in
  Darwin) os=darwin label=macOS ;;
  Linux) os=linux label=Linux ;;
  *) fail "unsupported system: $(uname -s) (on Windows use the setup .exe)" ;;
esac
platform="${os}_${arch}"

if command -v sha256sum >/dev/null 2>&1; then
  sha256() { sha256sum "$1" | cut -d' ' -f1; }
elif command -v shasum >/dev/null 2>&1; then
  sha256() { shasum -a 256 "$1" | cut -d' ' -f1; }
else
  fail "missing sha256sum or shasum"
fi

tmp=$(mktemp -d "${TMPDIR:-/tmp}/tramitedoc.XXXXXX")
pid=
trap '[ -z "$pid" ] || kill "$pid" 2>/dev/null; rm -rf "$tmp"' EXIT
trap 'exit 130' INT TERM

# <channel>.json: "version" and one download URL per platform, one key per line (read without jq).
manifest=$(curl -fsSL -H 'Cache-Control: no-cache' "$base/$channel.json" 2>/dev/null) ||
  fail "could not read $base/$channel.json"
version=$(printf '%s\n' "$manifest" | sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' | head -1)
url=$(printf '%s\n' "$manifest" | sed -n "s/.*\"$platform\": *\"\([^\"]*\)\".*/\1/p" | head -1)
[ -n "$version" ] && [ -n "$url" ] || fail "$channel.json has no agent for $platform"
file="${url##*/}"
case "$file" in "" | */* | .*) fail "invalid file name in $channel.json: $file" ;; esac

printf '\n  %sTramitedoc digital signature agent%s %s%s%s for %s%s\n\n' "$b" "$r" "$cyan" "$version" "$r" "$label" "$channel_label"

# Progress bar: "  ██████████░░░░░░░░░░  52%  5.1 / 9.9 MB"
# Braces in "${done}█": the macOS sh takes UTF-8 bytes after $name as part of the name.
mb() { awk -v n="$1" 'BEGIN { printf "%.1f", n / 1048576 }'; }
bar() {
  now=$1 total=$2 width=28
  pct=$((now * 100 / total)); [ "$pct" -le 100 ] || pct=100
  full=$((pct * width / 100)) i=0 done= left=
  while [ $i -lt $width ]; do
    if [ $i -lt $full ]; then done="${done}█"; else left="${left}░"; fi
    i=$((i + 1))
  done
  printf '\r  %s%s%s%s%s%s %3d%%  %s / %s MB ' "$cyan" "$done" "$r" "$d" "$left" "$r" "$pct" "$(mb "$now")" "$(mb "$total")"
}

step "Downloading $file"
total=$(curl -fsSLI "$url" 2>/dev/null | tr -d '\r' | awk 'tolower($1) == "content-length:" { n = $2 } END { print n + 0 }')
if [ -n "$tty" ] && [ "$total" -gt 0 ]; then
  curl -fsSL -o "$tmp/$file" "$url" &
  pid=$!
  while kill -0 "$pid" 2>/dev/null; do
    bar "$({ wc -c <"$tmp/$file"; } 2>/dev/null || echo 0)" "$total"
    sleep 0.2
  done
  wait "$pid" || { printf '\n'; fail "could not download $url"; }
  pid=
  bar "$total" "$total"
  printf '\n'
else
  curl -fsSL -o "$tmp/$file" "$url" || fail "could not download $url"
fi

expected=$(curl -fsSL "${url%/*}/SHA256SUMS" 2>/dev/null | awk -v f="$file" '$2 == f { print $1 }')
[ -n "$expected" ] || fail "${url%/*}/SHA256SUMS does not list $file"
actual=$(sha256 "$tmp/$file")
[ "$actual" = "$expected" ] || fail "SHA-256 mismatch (expected $expected, got $actual)"
ok "SHA-256 verified ${d}$actual${r}"

step "Installing"
if [ "$(id -u)" -eq 0 ]; then
  sudo() { "$@"; }
else
  note "Installing in $install_dir needs administrator rights."
  command sudo -p "  Password for $(id -un): " -v || fail "administrator rights are required"
fi

# Linux: the agent links libpcsclite (smart card readers, DNIe); without it it does not start.
if [ "$os" = linux ] && ! { ldconfig -p 2>/dev/null || /sbin/ldconfig -p 2>/dev/null; } | grep -q 'libpcsclite\.so\.1'; then
  note "Installing the smart card library (PC/SC) the agent needs."
  if command -v apt-get >/dev/null 2>&1; then
    sudo env DEBIAN_FRONTEND=noninteractive NEEDRESTART_MODE=a apt-get install -y -qq libpcsclite1 pcscd >/dev/null 2>&1
  elif command -v dnf >/dev/null 2>&1; then
    sudo dnf install -y -q pcsc-lite pcsc-lite-libs >/dev/null 2>&1
  elif command -v zypper >/dev/null 2>&1; then
    sudo zypper --non-interactive install pcsc-lite >/dev/null 2>&1
  elif command -v pacman >/dev/null 2>&1; then
    sudo pacman -S --noconfirm --needed pcsclite >/dev/null 2>&1
  else
    fail "install libpcsclite (pcsc-lite) with your package manager and run this again"
  fi || fail "could not install libpcsclite (pcsc-lite): install it and run this again"
fi

chmod 755 "$tmp/$file"
sudo mkdir -p "$install_dir"
sudo mv "$tmp/$file" "$bin"
[ "$os" = darwin ] && sudo xattr -d com.apple.quarantine "$bin" 2>/dev/null || true

if [ "$os" = darwin ]; then
  config_dir="$HOME/Library/Application Support/tramitedoc"
  log_dir="$HOME/Library/Logs/tramitedoc"
else
  config_dir="$HOME/.config/tramitedoc"
  log_dir="$config_dir/logs"
fi
mkdir -p "$config_dir/assets" "$log_dir" "$HOME/Documents/TDOCUMENTOS"

# Machine policy (same fields as installers/policy.sh). Without any of these variables an existing policy
# is kept; with any of them it is rewritten.
json_str() { printf '"%s"' "$(printf '%s' "$1" | sed 's/\\/\\\\/g; s/"/\\"/g')"; }
json_list() {
  out= old_ifs=$IFS
  set -f
  IFS=,
  for item in $1; do
    item=$(printf '%s' "$item" | sed 's/^[[:space:]]*//; s/[[:space:]]*$//')
    [ -z "$item" ] || out="${out:+$out, }$(json_str "$item")"
  done
  IFS=$old_ifs
  set +f
  printf '[%s]' "$out"
}
json_bool() { if [ "$1" = 0 ]; then printf false; else printf true; fi; }
if [ -n "${ORIGINS:-}${APIS:-}${CONFIRM:-}${CONTACT:-}${AUTOUPDATE:-}" ]; then
  if [ "$os" = darwin ]; then policy="/Library/Application Support/tramitedoc/policy.json"; else policy=/etc/tramitedoc/policy.json; fi
  fields="\"update_channel\": \"$channel\""
  [ -z "${ORIGINS:-}" ] || fields="$fields, \"allowed_origins\": $(json_list "$ORIGINS")"
  [ -z "${APIS:-}" ] || fields="$fields, \"trusted_apis\": $(json_list "$APIS")"
  [ -z "${CONFIRM:-}" ] || fields="$fields, \"confirm_signing\": $(json_bool "$CONFIRM")"
  [ -z "${CONTACT:-}" ] || fields="$fields, \"contact_email\": $(json_str "$CONTACT")"
  [ -z "${AUTOUPDATE:-}" ] || fields="$fields, \"auto_update\": $(json_bool "$AUTOUPDATE")"
  sudo mkdir -p "${policy%/*}"
  printf '{%s}\n' "$fields" | sudo tee "$policy" >/dev/null
  sudo chmod 644 "$policy"
  ok "Machine policy written ${d}$policy${r}"
  [ -z "${ORIGINS:-}" ] || note "Allowed web systems: $ORIGINS"
fi

# Start at every login.
if [ "$os" = darwin ]; then
  plist="$HOME/Library/LaunchAgents/pe.tramitedoc.agent.plist"
  # Pre-rename label: remove it so the old agent does not keep port $port.
  legacy="$HOME/Library/LaunchAgents/pe.gob.regionayacucho.tramitedoc.plist"
  launchctl unload "$legacy" 2>/dev/null || true
  rm -f "$legacy"
  mkdir -p "${plist%/*}"
  cat >"$plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>pe.tramitedoc.agent</string>
    <key>ProgramArguments</key>
    <array>
        <string>$bin</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <true/>
    <key>StandardOutPath</key>
    <string>$log_dir/agent.log</string>
    <key>StandardErrorPath</key>
    <string>$log_dir/agent.log</string>
</dict>
</plist>
EOF
  launchctl unload "$plist" 2>/dev/null || true
  launchctl load "$plist"
else
  unit="$HOME/.config/systemd/user/tramitedoc.service"
  mkdir -p "${unit%/*}"
  cat >"$unit" <<EOF
[Unit]
Description=Tramitedoc Agent
After=network.target

[Service]
Type=simple
ExecStart=$bin
Restart=always
RestartSec=5

[Install]
WantedBy=default.target
EOF
  if systemctl --user daemon-reload 2>/dev/null; then
    systemctl --user enable tramitedoc.service >/dev/null 2>&1
    systemctl --user restart tramitedoc.service
  else
    warn "No systemd user session: it will start at the next login ($unit)"
  fi
fi

# Root job that installs new versions (same as installers/update-task.sh, which this script cannot
# source: it runs from curl | sh). The agent skips it when the policy sets auto_update to false.
update_label=pe.tramitedoc.update
if [ "$os" = darwin ]; then
  daemon="/Library/LaunchDaemons/$update_label.plist"
  sudo tee "$daemon" >/dev/null <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>$update_label</string>
    <key>ProgramArguments</key>
    <array>
        <string>$bin</string>
        <string>update</string>
    </array>
    <key>StartInterval</key>
    <integer>21600</integer>
    <key>RunAtLoad</key>
    <true/>
    <key>LowPriorityIO</key>
    <true/>
</dict>
</plist>
EOF
  sudo chown root:wheel "$daemon"
  sudo chmod 644 "$daemon"
  sudo launchctl bootout system "$daemon" 2>/dev/null || true
  sudo launchctl bootstrap system "$daemon"
else
  sudo tee /etc/systemd/system/tramitedoc-update.service >/dev/null <<EOF
[Unit]
Description=Actualiza Tramitedoc Agent
After=network-online.target
Wants=network-online.target

[Service]
Type=oneshot
ExecStart=$bin update
EOF
  sudo tee /etc/systemd/system/tramitedoc-update.timer >/dev/null <<EOF
[Unit]
Description=Busca nuevas versiones de Tramitedoc Agent

[Timer]
OnBootSec=15min
OnUnitActiveSec=6h
RandomizedDelaySec=1h
Persistent=true

[Install]
WantedBy=timers.target
EOF
  sudo systemctl daemon-reload
  sudo systemctl enable --now tramitedoc-update.timer >/dev/null 2>&1
fi
if [ "${AUTOUPDATE:-1}" = 0 ]; then
  ok "Installed; it starts by itself at every login ${d}(automatic updates off)${r}"
else
  ok "Installed; it starts by itself at every login and keeps itself up to date"
fi

# The agent only speaks WebSocket and closes a plain HTTP request without an answer: curl then fails
# with "empty reply" (52) instead of "could not connect" (7), which is enough to know it is listening.
i=0 running=
while [ $i -lt 60 ]; do
  rc=0
  curl -s -o /dev/null --max-time 1 "http://127.0.0.1:$port/" 2>/dev/null || rc=$?
  case "$rc" in 7 | 28) ;; *) running=1; break ;; esac
  i=$((i + 1))
  sleep 0.5
done
if [ -n "$running" ]; then
  ok "Agent $version is running ${d}ws://127.0.0.1:$port${r}"
else
  warn "The agent does not answer on ws://127.0.0.1:$port yet: log out and back in (log: $log_dir/agent.log)"
fi

printf '\n  %sUninstall:%s curl -fsSL %s/uninstall.sh | sh\n\n' "$d" "$r" "$base"
