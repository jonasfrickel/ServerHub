#!/bin/zsh

# @raycast.schemaVersion 1
# @raycast.title ServerHub Launcher
# @raycast.mode silent
# @raycast.packageName ServerHub
# @raycast.icon ../../src-tauri/icons/32x32.png

set -eu
app_path="${SERVERHUB_APP_PATH:-/Applications/ServerHub.app}"
if [[ ! -d "$app_path" ]]; then
    printf 'ServerHub.app not found. Set SERVERHUB_APP_PATH or install it in Applications.\n' >&2
    exit 1
fi
/usr/bin/open -n -a "$app_path" --args --launcher