#!/usr/bin/env bash
# Manage the throw-away sshd container used by the integration tests.
#
#   scripts/test-sshd.sh up     generate test keys/password (once) and start the container
#   scripts/test-sshd.sh down   stop and remove the container
#   scripts/test-sshd.sh test   up + run the ignored integration tests
#
# Generated material lives in .test-sshd/ (git-ignored). It is only used
# against the local container on 127.0.0.1.
set -euo pipefail

cd "$(dirname "$0")/.."
DIR=.test-sshd
KEYS="$DIR/keys"
PORT="${TEST_SSHD_PORT:-2222}"

gen() {
    mkdir -p "$KEYS"
    chmod 700 "$DIR"
    if [ ! -f "$DIR/env" ]; then
        local pw pp
        pw="$(openssl rand -hex 16)"
        pp="$(openssl rand -hex 16)"
        umask 077
        cat > "$DIR/env" <<EOF
TEST_SSHD_HOST=127.0.0.1
TEST_SSHD_PORT=$PORT
TEST_PASSWORD=$pw
TEST_PASSPHRASE=$pp
TEST_KEY_DIR=$(pwd)/$KEYS
EOF
    fi
    # shellcheck disable=SC1091
    source "$DIR/env"
    [ -f "$KEYS/id_ed25519" ] || ssh-keygen -q -t ed25519 -N '' -C serverhub-test -f "$KEYS/id_ed25519"
    [ -f "$KEYS/id_ecdsa" ] || ssh-keygen -q -t ecdsa -b 256 -N '' -C serverhub-test -f "$KEYS/id_ecdsa"
    [ -f "$KEYS/id_rsa" ] || ssh-keygen -q -t rsa -b 3072 -N '' -C serverhub-test -f "$KEYS/id_rsa"
    [ -f "$KEYS/id_ed25519_pp" ] || ssh-keygen -q -t ed25519 -N "$TEST_PASSPHRASE" -C serverhub-test -f "$KEYS/id_ed25519_pp"
}

up() {
    gen
    # shellcheck disable=SC1091
    source "$DIR/env"
    export TEST_PASSWORD TEST_SSHD_PORT
    docker compose -f docker-compose.test.yml up -d --build
    for _ in $(seq 1 30); do
        if nc -z 127.0.0.1 "$PORT" 2>/dev/null; then
            echo "test sshd listening on 127.0.0.1:$PORT"
            return 0
        fi
        sleep 0.5
    done
    echo "test sshd did not come up" >&2
    docker compose -f docker-compose.test.yml logs >&2
    exit 1
}

down() {
    TEST_PASSWORD=unused docker compose -f docker-compose.test.yml down -v
}

case "${1:-up}" in
    up) up ;;
    down) down ;;
    test)
        up
        (cd src-tauri && cargo test --test integration_ssh -- --ignored --test-threads=1)
        ;;
    *) echo "usage: $0 up|down|test" >&2; exit 2 ;;
esac
