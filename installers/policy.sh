#!/bin/bash
# Writes the machine policy from ORIGINS, APIS, CONFIRM, CONTACT and the update settings UPDATE_URL, CHANNEL, AUTOUPDATE,
# ALLOW_UNSIGNED (sourced by the macOS and Linux install.sh).

json_list() {
    local out="" item
    IFS=',' read -ra items <<< "$1"
    for item in "${items[@]}"; do
        item="${item#"${item%%[![:space:]]*}"}"
        item="${item%"${item##*[![:space:]]}"}"
        [ -z "$item" ] && continue
        item="${item//\\/\\\\}"
        item="${item//\"/\\\"}"
        out="${out:+$out, }\"$item\""
    done
    echo "[$out]"
}

json_bool() { [ "$1" = "0" ] && echo false || echo true; }

# write_policy <path>: does nothing when every variable is empty (an existing policy is kept).
write_policy() {
    local path="$1" fields=""
    [ -z "${ORIGINS:-}${APIS:-}${CONFIRM:-}${CONTACT:-}${UPDATE_URL:-}${CHANNEL:-}${AUTOUPDATE:-}${ALLOW_UNSIGNED:-}" ] && return 0
    [ -n "${ORIGINS:-}" ] && fields="\"allowed_origins\": $(json_list "$ORIGINS")"
    [ -n "${APIS:-}" ] && fields="${fields:+$fields, }\"trusted_apis\": $(json_list "$APIS")"
    if [ "${CONFIRM:-}" = "0" ]; then
        fields="${fields:+$fields, }\"confirm_signing\": false"
    elif [ -n "${CONFIRM:-}" ]; then
        fields="${fields:+$fields, }\"confirm_signing\": true"
    fi
    [ -n "${CONTACT:-}" ] && fields="${fields:+$fields, }\"contact_email\": $(json_list "$CONTACT" | sed 's/^\[\(.*\)\]$/\1/')"
    [ -n "${UPDATE_URL:-}" ] && fields="${fields:+$fields, }\"update_url\": $(json_list "$UPDATE_URL" | sed 's/^\[\(.*\)\]$/\1/')"
    [ -n "${CHANNEL:-}" ] && fields="${fields:+$fields, }\"update_channel\": $(json_list "$CHANNEL" | sed 's/^\[\(.*\)\]$/\1/')"
    [ -n "${AUTOUPDATE:-}" ] && fields="${fields:+$fields, }\"auto_update\": $(json_bool "$AUTOUPDATE")"
    [ -n "${ALLOW_UNSIGNED:-}" ] && fields="${fields:+$fields, }\"allow_unsigned_updates\": $(json_bool "$ALLOW_UNSIGNED")"
    sudo install -d -m 755 "$(dirname "$path")"
    echo "{$fields}" | sudo tee "$path" > /dev/null
    sudo chmod 644 "$path"
    echo "✓ Política del equipo en $path"
}
