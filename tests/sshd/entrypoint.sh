#!/bin/sh
# Configures test users from mounted public keys and an env-provided password.
set -eu

: "${TEST_PASSWORD:?TEST_PASSWORD must be set}"

[ -f /etc/ssh/ssh_host_ed25519_key ] || ssh-keygen -q -t ed25519 -N '' -f /etc/ssh/ssh_host_ed25519_key

echo "pwuser:${TEST_PASSWORD}" | chpasswd

install_keys() {
    user="$1"; shift
    home="/home/$user"
    mkdir -p "$home/.ssh"
    : > "$home/.ssh/authorized_keys"
    for k in "$@"; do cat "/keys/$k" >> "$home/.ssh/authorized_keys"; done
    chown -R "$user:$user" "$home/.ssh"
    chmod 700 "$home/.ssh"
    chmod 600 "$home/.ssh/authorized_keys"
}

install_keys keyuser id_ed25519.pub id_ecdsa.pub id_rsa.pub
install_keys ppuser id_ed25519_pp.pub
# lock password login for key-only users
usermod -p '*' keyuser
usermod -p '*' ppuser

exec /usr/sbin/sshd -D -e
