#!/usr/bin/env bash
# Stage the ThingEdges device service into src-tauri/resources/device-service/ for ONE profile.
#   scripts/stage-device-service.sh --profile test|release
# macOS arm64 only. The package comes from a fixed place (DEVICE_SERVICE_DIST, default below),
# is checked against components.lock.json and ThingEdges' FILES.sha256 (every file), and the
# staged folder gets MANIFEST.sha256, which the app checks again at start-up.
#   - profile `test` needs lib/profile-test-*.jar, profile `release` must not have it;
#   - the package itself never holds a key. With --keys-file (or THINGEDU_DEVICE_KEYS_FILE) the key set
#     is written into the STAGED copy as default.env (scripts/write-default-env.py), before the
#     manifest, so the integrity check covers it; the file comes from outside the repository and
#     is never tracked. Without it the build is unkeyed: the Devices tile needs a user keys file.
set -euo pipefail

PROFILE=""
KEYS_FILE="${THINGEDU_DEVICE_KEYS_FILE:-}"
while [ $# -gt 0 ]; do
    case "$1" in
        --profile) PROFILE="${2:-}"; shift 2 ;;
        --keys-file) KEYS_FILE="${2:-}"; shift 2 ;;
        *) echo "usage: $0 --profile test|release [--keys-file <file outside the repo>]" >&2; exit 2 ;;
    esac
done
case "$PROFILE" in test|release) ;; *) echo "usage: $0 --profile test|release" >&2; exit 2 ;; esac

DESKTOP_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST="${DEVICE_SERVICE_DIST:-/Volumes/ExternalSSD/DevData/tmp/thingedges/device-service-dist}"
LOCK="$DESKTOP_DIR/components.lock.json"
OUT="$DESKTOP_DIR/src-tauri/resources/device-service"
SRC_DIR="$DIST/$([ "$PROFILE" = release ] && echo production || echo test)"
ZIP="$DIST/thingedges-device-service-macos-arm64-$([ "$PROFILE" = release ] && echo production || echo test).zip"

[ "$(uname -s)-$(uname -m)" = "Darwin-arm64" ] || { echo "stage-device-service: macOS arm64 only" >&2; exit 1; }
[ -d "$SRC_DIR" ] || { echo "stage-device-service: no package folder $SRC_DIR" >&2; exit 1; }

lock() { python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); print(eval(sys.argv[2], {"d": d}))' "$LOCK" "$1"; }
WANT_ZIP="$(lock "d['deviceService']['profiles']['$PROFILE']['zipSha256']")"
WANT_FILES="$(lock "d['deviceService']['filesSha256']")"

[ "$(shasum -a 256 "$DIST/FILES.sha256" | cut -d' ' -f1)" = "$WANT_FILES" ] || { echo "stage-device-service: FILES.sha256 is not the pinned one" >&2; exit 1; }
[ "$(shasum -a 256 "$ZIP" | cut -d' ' -f1)" = "$WANT_ZIP" ] || { echo "stage-device-service: $ZIP is not the pinned package" >&2; exit 1; }

# Every file of this profile, against ThingEdges' list.
SUB="$(basename "$SRC_DIR")"
n=0
while read -r hash path; do
    case "$path" in "$SUB"/*) ;; *) continue ;; esac
    [ "$(shasum -a 256 "$DIST/$path" | cut -d' ' -f1)" = "$hash" ] || { echo "stage-device-service: $path differs from FILES.sha256" >&2; exit 1; }
    n=$((n + 1))
done < "$DIST/FILES.sha256"
[ "$n" -ge 60 ] || { echo "stage-device-service: only $n files listed for $SUB" >&2; exit 1; }
# And nothing in the folder that the list does not know: every non-directory entry is either a
# listed regular file or a symlink that resolves to a listed regular file inside this folder.
extra="$(cd "$DIST" && find "$SUB" -type f | sort | comm -23 - <(grep " $SUB/" FILES.sha256 | sed 's/^[0-9a-f]*  //' | sort))"
[ -z "$extra" ] || { echo "stage-device-service: files not in FILES.sha256: $extra" >&2; exit 1; }
while read -r link; do
    [ -n "$link" ] || continue
    target="$(python3 -I -c 'import os,sys; print(os.path.realpath(sys.argv[1]))' "$DIST/$link")"
    case "$target" in
        "$(python3 -I -c 'import os,sys; print(os.path.realpath(sys.argv[1]))' "$DIST/$SUB")"/*) ;;
        *) echo "stage-device-service: symlink $link leaves the package" >&2; exit 1 ;;
    esac
    [ -f "$target" ] || { echo "stage-device-service: symlink $link does not point at a file" >&2; exit 1; }
    rel="${target#"$(python3 -I -c 'import os,sys; print(os.path.realpath(sys.argv[1]))' "$DIST")/"}"
    grep -q "  $rel\$" "$DIST/FILES.sha256" || { echo "stage-device-service: symlink $link points at $rel, which FILES.sha256 does not list" >&2; exit 1; }
done < <(cd "$DIST" && find "$SUB" -type l)

# The profile must be the one asked for.
if ls "$SRC_DIR"/lib/profile-test-*.jar >/dev/null 2>&1; then
    [ "$PROFILE" = test ] || { echo "stage-device-service: a TEST package cannot be staged as release" >&2; exit 1; }
else
    [ "$PROFILE" = release ] || { echo "stage-device-service: a release package cannot be staged as test" >&2; exit 1; }
fi

rm -rf "$OUT"
mkdir -p "$OUT"
# Symlinks (the JDK legal notices) are copied as the files they point to: Tauri follows them
# when it bundles resources, so the manifest must describe the same thing.
cp -RpL "$SRC_DIR/." "$OUT/"
# Owner-writable, so a later build can copy over its own earlier copy.
chmod -R u+w "$OUT"
chmod +x "$OUT/bin/thingedges-device-service" "$OUT"/runtime/bin/*

# The build's key set (optional), from a file outside the repository.
if [ -n "$KEYS_FILE" ]; then
    [ -f "$KEYS_FILE" ] || { echo "stage-device-service: keys file not found" >&2; exit 1; }
    case "$(cd "$(dirname "$KEYS_FILE")" && pwd -P)/" in
        "$DESKTOP_DIR"/*) echo "stage-device-service: the keys file must be outside the repository" >&2; exit 1 ;;
    esac
    python3 -I "$DESKTOP_DIR/scripts/write-default-env.py" "$KEYS_FILE" "$OUT/default.env"
else
    echo "NO KEYS EMBEDDED: this build is unkeyed. The Devices tile stays hidden unless the user has a device-service.env (0600) in the app data dir." >&2
fi

# The Temurin runtime inside is already signed and must stay as shipped (library validation
# needs all its parts from one signer); nothing here re-signs it.
# Manifest: profile header, then `<sha256>  <path>` for every file, sorted.
{
    echo "# profile: $PROFILE"
    echo "# source-commit: $(lock "d['deviceService']['sourceCommit']")"
    (cd "$OUT" && find . -type f ! -name MANIFEST.sha256 | sed 's|^\./||' | LC_ALL=C sort | while read -r f; do
        printf '%s  %s\n' "$(shasum -a 256 "$f" | cut -d' ' -f1)" "$f"
    done)
} > "$OUT/MANIFEST.sha256"
echo "staged device service ($PROFILE): $n files checked, $(wc -l < "$OUT/MANIFEST.sha256" | tr -d ' ') manifest lines, $(du -sh "$OUT" | cut -f1)"
