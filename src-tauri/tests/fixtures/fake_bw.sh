#!/bin/sh
set -eu
dir=$(dirname "$0")
for argument in "$@"; do
    case "$argument" in *FAKE-MASTER*|*FAKE-SESSION*|*FAKE-SSH*) exit 20 ;; esac
done
if [ "$1" = unlock ]; then
    [ "${SERVERHUB_BW_PASSWORD:-}" = FAKE-MASTER ] || exit 21
    printf FAKE-SESSION
    exit 0
fi
[ "${BW_SESSION:-}" = FAKE-SESSION ] || exit 22
printf '%s\n' "$*" >> "$dir/commands"
case "$1 ${2:-}" in
    "sync ") ;;
    "list folders") printf '[{"id":"folder-id","name":"ServerHub"}]' ;;
    "list items")
        if [ -f "$dir/items.json" ]; then cat "$dir/items.json";
        else printf '[{"id":"item-id","name":"test-server","folderId":"folder-id","notes":"preserve this note","login":{"username":"keep-user","password":"FAKE-SSH"}}]'; fi ;;
    "edit item"|"create item"|"create folder") cat > "$dir/input"; printf '{}' ;;
    "delete item") ;;
    *) if [ "$1" = sync ]; then exit 0; fi; exit 23 ;;
esac