#!/usr/bin/env bash
# One command: stage the device service for a profile and build the macOS arm64 .app and .dmg.
#   scripts/build-macos.sh --profile test|release
# test    -> API https://tn-api-test.bapbean.com + Notebook https://tn-test.bapbean.com, TEST package
# release -> API https://id.thing.ai.vn          + Notebook https://notebook.thing.ai.vn, release package
# The Rogo key set is never part of the bundle: the app reads it at run time from the untracked
# device-service.env in its data dir (or from its environment).
# Assumes the editor build, the link sidecar and the arduino resources are already staged
# (npm run stage:sidecar, npm run build:editor); set FULL=1 to run those steps too.
set -euo pipefail
PROFILE=""
while [ $# -gt 0 ]; do
    case "$1" in
        --profile) PROFILE="${2:-}"; shift 2 ;;
        *) echo "usage: $0 --profile test|release" >&2; exit 2 ;;
    esac
done
case "$PROFILE" in test|release) ;; *) echo "usage: $0 --profile test|release" >&2; exit 2 ;; esac

DESKTOP_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$DESKTOP_DIR"

"$DESKTOP_DIR/scripts/stage-device-service.sh" --profile "$PROFILE"

BEFORE="npm run build:shell-ui && npm run stage:frontend"
[ "${FULL:-0}" = 1 ] && BEFORE="npm run stage:sidecar && npm run build:editor && $BEFORE"

# build.rs refuses a mixed pair and a staged package of the other profile.
export THINGEDU_PROFILE="$PROFILE"
unset THINGEDU_API_BASE THINGEDU_WEB_BASE
CONFIG="$(python3 -I -c 'import json,sys; print(json.dumps({"build":{"beforeBuildCommand":sys.argv[1]},"bundle":{"resources":{"resources/device-service":"device-service","../THIRD-PARTY-NOTICES.md":"THIRD-PARTY-NOTICES.md"}}}))' "$BEFORE")"
npx tauri build --bundles app,dmg --config "$CONFIG"
