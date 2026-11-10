#!/bin/bash
# installers/policy.sh: writes the machine policy from ORIGINS, APIS and CONFIRM (sourced by the macOS and Linux install.sh).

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

# write_policy <path>: does nothing when ORIGINS, APIS and CONFIRM are all empty (an existing policy is kept).
write_policy() {
    local path="$1" fields=""
    [ -z "${ORIGINS:-}${APIS:-}${CONFIRM:-}" ] && return 0
    [ -n "${ORIGINS:-}" ] && fields="\"allowed_origins\": $(json_list "$ORIGINS")"
    [ -n "${APIS:-}" ] && fields="${fields:+$fields, }\"trusted_apis\": $(json_list "$APIS")"
    if [ "${CONFIRM:-}" = "0" ]; then
        fields="${fields:+$fields, }\"confirm_signing\": false"
    elif [ -n "${CONFIRM:-}" ]; then
        fields="${fields:+$fields, }\"confirm_signing\": true"
    fi
    sudo install -d -m 755 "$(dirname "$path")"
    echo "{$fields}" | sudo tee "$path" > /dev/null
    sudo chmod 644 "$path"
    echo "✓ Política del equipo en $path"
}
