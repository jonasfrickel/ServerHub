#!/usr/bin/env bash
# Start the Tauri dev app against a throw-away Docker sshd only.
# The backend rejects non-loopback addresses in this profile.
set -euo pipefail

cd "$(dirname "$0")/.."
scripts/test-sshd.sh up

profile="$PWD/.test-sshd/isolated"
mkdir -p "$profile"
if [ ! -f "$profile/config.yaml" ]; then
    cat > "$profile/config.yaml" <<EOF
version: 1
settings:
  poll_interval_s: 20
  use_system_known_hosts: false
servers:
  - id: docker-test
    name: "Local Docker SSH Test"
    user: keyuser
    port: 2222
    auth: key
    key_path: "$PWD/.test-sshd/keys/id_ed25519"
    network_aware: false
    addresses:
      - { type: public, host: "127.0.0.1" }
    collectors: [cpu, memory, temperature, disk, network, throttling, docker, wireguard]
EOF
fi
export SERVERHUB_HOME="$profile"
exec npm run tauri dev
