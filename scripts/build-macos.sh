#!/usr/bin/env bash
# One command: stage the device service for a profile and build the macOS arm64 .app and .dmg.
#   scripts/build-macos.sh --profile test|release
# test    -> API https://tn-api-test.bapbean.com + Notebook https://tn-test.bapbean.com, TEST package
# release -> API https://id.thing.ai.vn          + Notebook https://notebook.thing.ai.vn, release package
# Keys: with --keys-file <file outside the repo> the Rogo key set is written into the bundle as
# device-service/default.env (build time only, never in git); such a build contains an app secret, is
# for the team only, and its dmg is named *-keyed.dmg. Without it the build is unkeyed: the Devices
# tile needs the user's own device-service.env. No environment variable adds keys. The finished app
# is checked with scripts/check-bundle-keys.sh, then the app and dmg with scripts/check-bundle.sh;
# the build fails if either does.
# A release build always starts from the editor's dependencies and libraries (npm ci, build:libs),
# then stages the link and builds the editor: the pin check sees the sources only, not what was built
# from them earlier. A test build reuses what is already staged unless FULL=1.
set -euo pipefail
PROFILE=""
KEYS_FILE=""
while [ $# -gt 0 ]; do
    case "$1" in
        --profile) PROFILE="${2:-}"; shift 2 ;;
        --keys-file) KEYS_FILE="${2:-}"; shift 2 ;;
        *) echo "usage: $0 --profile test|release [--keys-file <file outside the repo>]" >&2; exit 2 ;;
    esac
done
case "$PROFILE" in test|release) ;; *) echo "usage: $0 --profile test|release" >&2; exit 2 ;; esac

DESKTOP_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$DESKTOP_DIR"

# Also without FULL=1: the staged sidecar and editor build must come from the pinned checkouts.
"$DESKTOP_DIR/scripts/check-components.sh" editor link

"$DESKTOP_DIR/scripts/stage-device-service.sh" --profile "$PROFILE" ${KEYS_FILE:+--keys-file "$KEYS_FILE"}

BEFORE="npm run build:shell-ui && npm run stage:frontend"
if [ "$PROFILE" = release ] || [ "${FULL:-0}" = 1 ]; then
    BEFORE="npm --prefix ../thingblock-editor ci && npm --prefix ../thingblock-editor run build:libs && npm run stage:sidecar && npm run build:editor && $BEFORE"
fi

# build.rs refuses a mixed pair and a staged package of the other profile.
export THINGEDU_PROFILE="$PROFILE"
unset THINGEDU_API_BASE THINGEDU_WEB_BASE
CONFIG="$(python3 -I -c 'import json,sys; print(json.dumps({"build":{"beforeBuildCommand":sys.argv[1]},"bundle":{"resources":{"resources/device-service":"device-service","../THIRD-PARTY-NOTICES.md":"THIRD-PARTY-NOTICES.md"}}}))' "$BEFORE")"
BUNDLE="${CARGO_TARGET_DIR:-$DESKTOP_DIR/src-tauri/target}/release/bundle"
STAMP="$(mktemp)"
trap 'rm -f "$STAMP"' EXIT
npx tauri build --bundles app,dmg --config "$CONFIG"

# Name the keyed dmg first: a failed check must not leave one that looks unkeyed.
if [ -n "$KEYS_FILE" ]; then
    find "$BUNDLE/dmg" -maxdepth 1 -name '*.dmg' ! -name '*-keyed.dmg' -newer "$STAMP" | while read -r dmg; do
        mv -f "$dmg" "${dmg%.dmg}-keyed.dmg"
    done
fi
# The keys on their own first, so that this guard does not depend on anything else being in order.
"$DESKTOP_DIR/scripts/check-bundle-keys.sh" "$BUNDLE/macos/ThingEdu.app" ${KEYS_FILE:+"$KEYS_FILE"}
DMG="$(find "$BUNDLE/dmg" -maxdepth 1 -name '*.dmg' -newer "$STAMP" | head -1)"
[ -n "$DMG" ] || { echo "build-macos: no new dmg in $BUNDLE/dmg" >&2; exit 1; }
"$DESKTOP_DIR/scripts/check-bundle.sh" "$BUNDLE/macos/ThingEdu.app" "$DMG" --profile "$PROFILE" \
    ${KEYS_FILE:+--keys-file "$KEYS_FILE"}
