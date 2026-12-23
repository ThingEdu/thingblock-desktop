#!/usr/bin/env bash
# After a build: the device-service key set must be in the app in exactly ONE file
# (Contents/Resources/device-service/default.env) for a keyed build, and in none for an unkeyed one.
#   scripts/check-bundle-keys.sh <ThingEdu.app> [keys-file]        (keys-file: the file the build used)
# Prints counts and file names only; never a value.
set -euo pipefail
APP="${1:?usage: check-bundle-keys.sh <app> [keys-file]}"
KEYS="${2:-}"
if [ -z "$KEYS" ]; then
    n="$({ grep -rlE 'THINGEDGES_APP_SECRET=' "$APP" 2>/dev/null || true; } | wc -l | tr -d ' ')"
    echo "unkeyed check: files naming a bundled secret: $n"
    [ "$n" = 0 ] && exit 0 || exit 1
fi
fail=0
# The same two spellings write-default-env.py accepts.
for name in APP_KEY APP_SECRET; do
    other="$([ "$name" = APP_KEY ] && echo 'THINGEDGES_APP_ID|APP_ID' || echo THINGEDGES_APP_SECRET)"
    value="$(grep -E "^($name|$other)=" "$KEYS" | head -1 | cut -d= -f2- | tr -d "\"' " || true)"
    [ -n "$value" ] || { echo "$name missing in the keys file"; exit 2; }
    files="$(grep -rlF -- "$value" "$APP" 2>/dev/null | sed "s|^$APP/||" || true)"
    count="$(printf '%s' "$files" | grep -c . || true)"
    echo "$name: in $count file(s): $files"
    [ "$files" = "Contents/Resources/device-service/default.env" ] || fail=1
done
[ "$fail" = 0 ] && echo "OK: the key set is only in default.env" || { echo "FAIL: unexpected files hold the key set"; exit 1; }
