#!/usr/bin/env sh
# Fills the LAN address of this machine into the .env file of the repository.
#
# The backend tells the phones and the dashboard which address to reach, so the
# address has to be the one of the local network and not the one of a virtual
# adapter. The script takes the address of the first adapter that carries a
# private address and is not a virtual one, and writes it as
# SPO2_ADVERTISED_HOST.
#
# An address that is already in the .env file is a manual override and stays as
# it is. Set SPO2_FORCE=1 to replace it with the detected address.

set -eu

env_file="${SPO2_ENV_FILE:-$(dirname "$0")/../.env}"
force="${SPO2_FORCE:-0}"

# Lists the addresses of the adapters with their names.
list_addresses() {
    if command -v ip >/dev/null 2>&1; then
        ip -4 -o addr show scope global 2>/dev/null | awk '{
            address = $4
            sub(/\/.*$/, "", address)
            print $2, address
        }'
    elif command -v ifconfig >/dev/null 2>&1; then
        ifconfig -4 2>/dev/null | awk '
            /^[a-zA-Z0-9]/ { iface = $1; sub(/:$/, "", iface) }
            /inet / { address = $2; gsub(/[^0-9.]/, "", address); print iface, address }
        '
    else
        echo "Neither ip nor ifconfig was found." >&2
        exit 1
    fi
}

# Takes the first address of the local network.
detect_address() {
    list_addresses | awk '
        {
            iface = $1
            address = $2
            if (iface ~ /^(lo$|docker|br-|veth|virbr|vmnet|vboxnet|wg|tun|tap|zt|tailscale|utun|ham|vpn)/) next
            if (address ~ /^10\./ || address ~ /^192\.168\./) { print address; exit }
            if (address ~ /^172\.(1[6-9]|2[0-9]|3[01])\./) { print address; exit }
        }'

}

# Reads a value out of the environment file.
read_value() {
    [ -f "$env_file" ] || return 0
    sed -n "s/^$1=//p" "$env_file" | head -n 1
}

# Writes a value into the environment file and keeps the other lines.
write_value() {
    name="$1"
    value="$2"
    temporary="$(mktemp)"
    if [ -f "$env_file" ]; then
        if grep -q "^$name=" "$env_file"; then
            sed "s|^$name=.*|$name=$value|" "$env_file" > "$temporary"
        else
            cp "$env_file" "$temporary"
            printf '%s=%s\n' "$name" "$value" >> "$temporary"
        fi
    else
        printf '%s=%s\n' "$name" "$value" > "$temporary"
    fi
    mv "$temporary" "$env_file"
}

detected="$(detect_address)"
if [ -z "$detected" ]; then
    echo "No address of the local network was found. Set SPO2_ADVERTISED_HOST in the .env file by hand." >&2
    exit 1
fi

current="$(read_value SPO2_ADVERTISED_HOST)"
if [ -n "$current" ] && [ "$current" != "$detected" ] && [ "$force" != "1" ]; then
    echo "The .env file keeps the address $current, and $detected is the address of this machine."
    echo "Set SPO2_FORCE=1 to replace it with the detected address."
    exit 0
fi

write_value SPO2_ADVERTISED_HOST "$detected"
echo "The address of the local network is $detected and is written into $env_file."
