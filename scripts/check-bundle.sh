#!/usr/bin/env bash
# Static checks of the finished macOS app. Tauri answers a missing frontend file with the home page
# instead of an error, so a missing piece breaks silently on the user's computer: look for it here.
#   scripts/check-bundle.sh <ThingEdu.app | .dmg> [<.dmg>] [--profile release|test]
#                           [--keys-file <file>] [--baseline <older ThingEdu.app>] [--notarized]
# --notarized expects the output of sign-and-notarize-macos.sh (Developer ID, hardened runtime,
# stapled ticket) instead of the ad-hoc signature of a team build.
# With an app and a dmg, the app inside the dmg must be the one checked. --baseline only reports what
# the older app had and this one has not; it does not change the result.
# The expected values come from this checkout (the version, the staged frontend and link, the lock
# file), so run it on the machine that built. Nothing of a key is ever printed.
# Exit: 0 all passed, 1 something failed, 2 wrong usage. It does not open the app: do that too.
set -uo pipefail

usage() {
    echo "usage: $0 <ThingEdu.app|.dmg> [<.dmg>] [--profile release|test] [--keys-file <file>] [--baseline <app>] [--notarized]" >&2
    exit 2
}

PROFILE=release
KEYS_FILE=""
BASELINE=""
NOTARIZED=""
TARGET=""
DMG=""
while [ $# -gt 0 ]; do
    case "$1" in
        --profile) PROFILE="${2:-}"; shift 2 || usage ;;
        --keys-file) KEYS_FILE="${2:-}"; shift 2 || usage ;;
        --baseline) BASELINE="${2:-}"; shift 2 || usage ;;
        --notarized) NOTARIZED=1; shift ;;
        -*) usage ;;
        *) if [ -z "$TARGET" ]; then TARGET="$1"; elif [ -z "$DMG" ]; then DMG="$1"; else usage; fi; shift ;;
    esac
done
case "$PROFILE" in test|release) ;; *) usage ;; esac
[ -n "$TARGET" ] || usage

SCRIPTS="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="${CHECK_BUNDLE_REPO:-$(dirname "$SCRIPTS")}"
MIN_MB="${CHECK_BUNDLE_MIN_MB:-300}"
MAX_MB="${CHECK_BUNDLE_MAX_MB:-1200}"

TMP="$(mktemp -d)"
MOUNT=""
cleanup() {
    [ -z "$MOUNT" ] || hdiutil detach "$MOUNT" -quiet || hdiutil detach "$MOUNT" -force -quiet
    rm -rf "$TMP"
}
trap cleanup EXIT

mount_dmg() {
    mkdir -p "$TMP/mnt"
    hdiutil attach "$1" -readonly -nobrowse -noautoopen -mountpoint "$TMP/mnt" -quiet || return 1
    MOUNT="$TMP/mnt"
}

APP="$TARGET"
FROM_DMG=""
case "$TARGET" in
    *.dmg)
        [ -z "$DMG" ] || usage
        DMG="$TARGET"
        FROM_DMG=1
        mount_dmg "$DMG" || { echo "check-bundle: cannot mount $DMG" >&2; exit 1; }
        APP="$MOUNT/ThingEdu.app"
        ;;
esac
APP="${APP%/}"
[ -d "$APP/Contents" ] || { echo "check-bundle: no app at $APP" >&2; exit 1; }

C="$APP/Contents"
RES="$C/Resources"
MAIN="$C/MacOS/ThingEdu"
LINK="$C/MacOS/thingblock-link"
strings -a "$MAIN" > "$TMP/main.strings" 2>/dev/null || true
strings -a "$LINK" > "$TMP/link.strings" 2>/dev/null || true

passed=0
failed=0
skipped=0
REASONS=()
SKIP=""
bad() { REASONS+=("$*"); }
in_app() { grep -qF -- "$1" "$TMP/main.strings"; }
lock() { python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); print(eval(sys.argv[2],{"d":d}))' "$REPO/components.lock.json" "$1" 2>/dev/null; }

check() { # number, title, function
    REASONS=()
    SKIP=""
    "$3"
    if [ -n "$SKIP" ]; then
        skipped=$((skipped + 1))
        echo "SKIP $1 $2: $SKIP"
    elif [ ${#REASONS[@]} -eq 0 ]; then
        passed=$((passed + 1))
        echo "PASS $1 $2"
    else
        failed=$((failed + 1))
        echo "FAIL $1 $2"
        printf '       - %s\n' "${REASONS[@]}"
    fi
}

plist() { plutil -extract "$1" raw -o - "$C/Info.plist" 2>/dev/null; }

c_plist() {
    local version key value
    version="$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["version"])' "$REPO/src-tauri/tauri.conf.json" 2>/dev/null)"
    [ -n "$version" ] || bad "no version in $REPO/src-tauri/tauri.conf.json"
    [ "$(plist CFBundleName)" = ThingEdu ] || bad "CFBundleName is '$(plist CFBundleName)', not ThingEdu"
    for key in CFBundleShortVersionString CFBundleVersion; do
        [ "$(plist $key)" = "$version" ] || bad "$key is '$(plist $key)', tauri.conf.json says '$version'"
    done
    for key in NSCameraUsageDescription NSLocalNetworkUsageDescription NSBluetoothAlwaysUsageDescription; do
        value="$(plist $key)"
        [ -n "$value" ] || bad "$key is missing"
        case "$value" in *ThingBlock*) bad "$key still says ThingBlock" ;; esac
    done
}

# The hashed js and css names a built index.html asks for, under a prefix.
entry_assets() { grep -oE "\"${2//./\\.}assets/index-[A-Za-z0-9_-]+\.(js|css)\"" "$1" | tr -d '"'; }

require_entry_assets() { # staged index.html, prefix as written there (the home window's is relative: ./)
    local name names
    if [ ! -f "$1" ]; then
        bad "nothing to compare with: no $1"
        return
    fi
    names="$(entry_assets "$1" "$2")"
    for ext in js css; do
        # Not a pipe: grep -q stopping early would fail it under pipefail.
        grep -q "\.$ext\$" <<< "$names" || bad "$1 names no $2assets/index-*.$ext"
    done
    for name in $names; do
        in_app "${name#.}" || bad "not in the app: ${name#.}"
    done
}

c_editor() {
    require_entry_assets "$REPO/frontend/editor/index.html" /editor/
    in_app /editor/index.html || bad "not in the app: /editor/index.html"
    in_app /editor/assets/ || bad "no file under /editor/assets/ in the app"
    ! in_app /editor/blocksonly.js || bad "the app still holds /editor/blocksonly.js (the 0.8 editor)"
}

c_shell() { require_entry_assets "$REPO/shell-ui/dist/index.html" ./; }

c_resources() {
    local fetch="$REPO/../thingblock-editor/apps/thingblock/scripts/fetch-ai-models.mjs" name sha staged dir mb
    for name in gesture_recognizer.task pose_landmarker_lite.task; do
        in_app "/editor/static/ai-models/$name" || bad "not in the app: /editor/static/ai-models/$name"
        sha="$(grep -A2 "file: '$name'" "$fetch" 2>/dev/null | grep -oE "[0-9a-f]{64}" | head -1)"
        staged="$REPO/frontend/editor/static/ai-models/$name"
        if [ -z "$sha" ]; then
            bad "no pinned SHA-256 for $name in the editor checkout"
        elif [ "$(shasum -a 256 "$staged" 2>/dev/null | cut -d' ' -f1)" != "$sha" ]; then
            bad "$staged is missing or has another SHA-256 than the editor pins"
        fi
    done
    for name in vision_wasm_internal.js vision_wasm_internal.wasm vision_wasm_nosimd_internal.js vision_wasm_nosimd_internal.wasm; do
        in_app "/editor/static/mediapipe/wasm/$name" || bad "not in the app: /editor/static/mediapipe/wasm/$name"
    done
    in_app /editor/static/blocks-media/default/ || bad "no blocks-media in the app"
    for dir in thingblock-resource/extensions thingblock-resource/shared arduino/data/packages/arduino; do
        [ -n "$(ls -A "$RES/$dir" 2>/dev/null)" ] || bad "missing or empty: Resources/$dir"
    done
    [ -f "$RES/arduino/arduino-cli.yaml" ] || bad "missing: Resources/arduino/arduino-cli.yaml"
    [ ! -e "$RES/arduino/data/inventory.yaml" ] || bad "Resources/arduino/data/inventory.yaml carries this computer's installation id"
    mb=$(($(du -sk "$APP" | cut -f1) / 1024))
    { [ "$mb" -ge "$MIN_MB" ] && [ "$mb" -le "$MAX_MB" ]; } || bad "the app is $mb MB, expected $MIN_MB to $MAX_MB MB"
}

c_hosts() {
    local host
    if [ "$PROFILE" = release ]; then
        for host in id.thing.ai.vn notebook.thing.ai.vn; do
            in_app "$host" || bad "the app does not hold $host"
        done
        for host in tn-api-test tn-test; do
            ! grep -qF "$host" "$TMP/main.strings" "$TMP/link.strings" || bad "a release build holds the test host name $host"
        done
    else
        for host in tn-api-test tn-test; do
            in_app "$host" || bad "a test build does not hold the test host name $host"
        done
    fi
}

arm64_only() { [ "$(lipo -archs "$1" 2>/dev/null)" = arm64 ] || bad "${1#"$APP"/} is not an arm64 binary"; }

# SHA-256 of a Mach-O without its signature: the bundler signs the sidecar again. Removing a
# signature leaves the memory size of the segment that held it, which differs between the linker's
# signature and codesign's, so give both files the same signature before taking it off.
unsigned_sha() {
    cp "$1" "$TMP/unsigned" 2>/dev/null || return 1
    codesign --force --sign - --identifier unsigned "$TMP/unsigned" 2>/dev/null || return 1
    codesign --remove-signature "$TMP/unsigned" 2>/dev/null || true
    shasum -a 256 "$TMP/unsigned" | cut -d' ' -f1
    rm -f "$TMP/unsigned"
}

c_link() {
    local built="$REPO/src-tauri/binaries/thingblock-link-aarch64-apple-darwin" message
    arm64_only "$LINK"
    # Run a copy: a process started from inside the bundle is filed under the app's bundle id.
    mkdir -p "$TMP/run"
    cp "$LINK" "$TMP/run/thingblock-link" 2>/dev/null && "$TMP/run/thingblock-link" --help > /dev/null 2>&1 \
        || bad "thingblock-link does not run (--help)"
    if [ ! -f "$built" ]; then
        bad "nothing to compare with: no $built"
    elif [ "$(unsigned_sha "$LINK")" != "$(unsigned_sha "$built")" ]; then
        bad "thingblock-link is not the file that was just built ($built)"
    fi
    message="$("$SCRIPTS/check-components.sh" link 2>&1)" || bad "$message"
    arm64_only "$RES/bin/arduino-cli"
    "$RES/bin/arduino-cli" version > /dev/null 2>&1 || bad "Resources/bin/arduino-cli does not run"
}

c_device_service() {
    local d="$RES/device-service" f extra
    if [ ! -f "$d/MANIFEST.sha256" ]; then
        bad "no Resources/device-service/MANIFEST.sha256"
        return
    fi
    grep -qx "# profile: $PROFILE" "$d/MANIFEST.sha256" || bad "the package is not of profile $PROFILE"
    grep -qx "# source-commit: $(lock "d['deviceService']['sourceCommit']")" "$d/MANIFEST.sha256" \
        || bad "the package is not from the commit pinned in components.lock.json"
    while IFS= read -r f; do
        [ -z "$f" ] || bad "differs from the manifest: $f"
    done < <(cd "$d" && grep -v '^#' MANIFEST.sha256 | shasum -a 256 -c 2>/dev/null | grep -v ': OK$')
    extra="$(comm -23 <(cd "$d" && find . \( -type f -o -type l \) ! -name MANIFEST.sha256 | sed 's|^\./||' | LC_ALL=C sort) \
        <(grep -v '^#' "$d/MANIFEST.sha256" | sed 's/^[0-9a-f]*  //' | LC_ALL=C sort) | head -5)"
    [ -z "$extra" ] || bad "files the manifest does not list: $(echo "$extra" | tr '\n' ' ')"
    if ls "$d"/lib/profile-test-*.jar > /dev/null 2>&1; then
        [ "$PROFILE" = test ] || bad "a release build holds lib/profile-test-*.jar"
    else
        [ "$PROFILE" = release ] || bad "a test build has no lib/profile-test-*.jar"
    fi
    for f in bin/thingedges-device-service runtime/bin/java; do
        [ -x "$d/$f" ] || bad "not executable: Resources/device-service/$f"
    done
}

c_keys() {
    local keyed="" name files output
    for name in "$TARGET" "$DMG"; do
        case "$(basename "$name")" in *-keyed*) keyed=1 ;; esac
    done
    if [ -n "$KEYS_FILE" ]; then
        output="$("$SCRIPTS/check-bundle-keys.sh" "$APP" "$KEYS_FILE" 2>&1)" || bad "$output"
        [ -z "$DMG" ] || case "$(basename "$DMG")" in
            *-keyed*) ;;
            *) bad "the dmg of a keyed build must be named *-keyed.dmg" ;;
        esac
    elif [ -n "$keyed" ]; then
        files="$(grep -rlE 'THINGEDGES_APP_SECRET=' "$APP" 2>/dev/null | sed "s|^$APP/||")"
        [ "$files" = Contents/Resources/device-service/default.env ] \
            || bad "named -keyed, so the key set must be in device-service/default.env and nowhere else (found in: ${files:-no file})"
    else
        output="$("$SCRIPTS/check-bundle-keys.sh" "$APP" 2>&1)" || bad "not named -keyed, but it holds a key set: $output"
    fi
}

c_signature() {
    local output f
    output="$(codesign --verify --deep --strict "$APP" 2>&1)" || bad "codesign --verify --deep --strict: $output"
    for f in "$MAIN" "$LINK"; do
        codesign --verify --strict "$f" 2>/dev/null || bad "invalid signature: ${f#"$APP"/}"
        # Read the whole answer first: grep -q stopping early would fail the pipe.
        output="$(codesign -dv "$f" 2>&1)"
        [ -n "$NOTARIZED" ] || grep -qx 'Signature=adhoc' <<< "$output" || bad "not signed ad-hoc: ${f#"$APP"/}"
    done
    for f in "$RES/bin/arduino-cli" "$RES/device-service/runtime/bin/java"; do
        codesign --verify --strict "$f" 2>/dev/null || bad "invalid or no signature: ${f#"$APP"/}"
    done
}

# Every Mach-O, also inside jars: what the notary service looks at.
c_notarized() {
    local line
    while IFS= read -r line; do
        [ -z "$line" ] || bad "$line"
    done < <(python3 -I - "$APP" "$SCRIPTS" <<'PY'
import os, subprocess, sys, tempfile, zipfile

app = sys.argv[1]
sys.path.insert(0, sys.argv[2])
sys.dont_write_bytecode = True
from macos_sign import is_macho

problems = []
def check(path, short):
    out = subprocess.run(['codesign', '-dvv', path], capture_output=True, text=True, errors='replace').stderr
    if subprocess.run(['codesign', '--verify', '--strict', path], capture_output=True).returncode:
        problems.append('invalid signature: ' + short)
    elif 'Authority=Developer ID Application:' not in out:
        problems.append('not signed with a Developer ID: ' + short)
    elif 'runtime' not in out.split('flags=')[1].split()[0]:
        problems.append('no hardened runtime: ' + short)
    elif '\nTimestamp=' not in out:
        problems.append('no secure timestamp: ' + short)

with tempfile.TemporaryDirectory() as tmp:
    for top, _, files in os.walk(app):
        for name in files:
            path = os.path.join(top, name)
            if os.path.islink(path):
                continue
            with open(path, 'rb') as f:
                head = f.read(8)
            short = os.path.relpath(path, app)
            if is_macho(head):
                check(path, short)
            elif head[:4] == b'PK\x03\x04':
                with zipfile.ZipFile(path) as jar:
                    for info in jar.infolist():
                        with jar.open(info) as f:
                            if not is_macho(f.read(8)):
                                continue
                        check(jar.extract(info, tmp), short + ' ! ' + info.filename)
print('\n'.join(problems[:15]))
if len(problems) > 15:
    print('and %d more' % (len(problems) - 15))
PY
    )
}

# Gatekeeper's own answer, and the tickets that let it answer without a network.
c_gatekeeper() {
    local output
    output="$(codesign --verify --deep --strict "$APP" 2>&1)" || bad "codesign --verify --deep --strict: $output"
    output="$(spctl --assess --type execute -vv "$APP" 2>&1)" || bad "spctl app: $output"
    grep -q 'source=Notarized Developer ID' <<< "$output" || bad "spctl does not call the app notarized"
    output="$(xcrun stapler validate "$APP" 2>&1)" || bad "no stapled ticket on the app: $output"
    if [ -z "$DMG" ]; then
        bad "no dmg given"
        return
    fi
    output="$(spctl --assess --type open --context context:primary-signature -vv "$DMG" 2>&1)" || bad "spctl dmg: $output"
    output="$(xcrun stapler validate "$DMG" 2>&1)" || bad "no stapled ticket on the dmg: $output"
}

c_links() {
    local line
    while IFS= read -r line; do
        [ -z "$line" ] || bad "$line"
    done < <(python3 -I - "$APP" <<'PY'
import os, subprocess, sys

app = os.path.realpath(sys.argv[1])
magics = {b'\xcf\xfa\xed\xfe', b'\xce\xfa\xed\xfe', b'\xca\xfe\xba\xbe'}
machos, problems = [], []
for top, dirs, files in os.walk(app):
    for name in dirs + files:
        path = os.path.join(top, name)
        short = os.path.relpath(path, app)
        if os.path.islink(path):
            if not os.path.exists(path):
                problems.append('broken link: ' + short)
            elif not os.path.realpath(path).startswith(app + os.sep):
                problems.append('link leaves the app: ' + short)
        elif os.path.isfile(path):
            with open(path, 'rb') as f:
                head = f.read(8)
            # 0xcafebabe also starts a Java class file; a universal binary has few architectures.
            if head[:4] in magics and not (head[:4] == b'\xca\xfe\xba\xbe' and int.from_bytes(head[4:], 'big') > 20):
                machos.append(path)
foreign = ('/opt/homebrew/', '/usr/local/', '/Volumes/', '/Users/')
for path in machos:
    out = subprocess.run(['otool', '-L', path], capture_output=True, text=True, errors='replace').stdout
    for line in out.splitlines():
        if line.startswith('\t') and line.strip().startswith(foreign):
            problems.append(os.path.relpath(path, app) + ' needs ' + line.split()[0])
if not machos:
    problems.append('no Mach-O file found')
problems = sorted(set(problems))
print('\n'.join(problems[:15]))
if len(problems) > 15:
    print('and %d more' % (len(problems) - 15))
PY
    )
}

pushed() { # directory, commit, name
    if ! git -C "$1" rev-parse --git-dir > /dev/null 2>&1; then
        bad "no $3 checkout at $1"
    elif [ -z "$2" ] || [ -z "$(git -C "$1" branch -r --contains "$2" 2>/dev/null)" ]; then
        bad "$3 commit ${2:-unknown} is on no remote branch: push it (the app's source must be public, AGPL)"
    fi
}

c_licences() {
    grep -q MediaPipe "$RES/THIRD-PARTY-NOTICES.md" 2>/dev/null || bad "Resources/THIRD-PARTY-NOTICES.md is missing or does not name MediaPipe"
    pushed "$REPO" "$(git -C "$REPO" rev-parse HEAD 2>/dev/null)" desktop
    [ -z "$(git -C "$REPO" status --porcelain --untracked-files=no 2>/dev/null)" ] \
        || bad "the desktop checkout has uncommitted changes"
    pushed "$REPO/../thingblock-editor" "$(lock "d['editor']['commit']")" editor
    pushed "$REPO/../thingblock-link" "$(lock "d['link']['commit']")" link
}

c_dmg() {
    local differences
    if [ -z "$DMG" ]; then
        SKIP="no dmg given"
        return
    fi
    if [ -z "$FROM_DMG" ]; then
        if ! mount_dmg "$DMG"; then
            bad "cannot mount $DMG"
            return
        fi
        differences="$(diff -rq "$APP" "$MOUNT/ThingEdu.app" 2>&1 | head -5)"
        [ -z "$differences" ] || bad "the app in the dmg differs from the checked one: $differences"
    fi
    echo "       sha256 $(shasum -a 256 "$DMG" | cut -d' ' -f1)  $(basename "$DMG")"
}

echo "check-bundle: $TARGET (profile $PROFILE)"
check 1 "Info.plist: name, version, permission texts" c_plist
check 2 "programming window (editor) inside the app" c_editor
check 3 "home window inside the app" c_shell
check 4 "resources: Camera AI models and runtime, blocks, packs, Arduino, size" c_resources
check 5 "server host names" c_hosts
check 6 "link and arduino-cli" c_link
check 7 "device service package" c_device_service
check 8 "Rogo keys" c_keys
check 9 "signatures" c_signature
check 10 "libraries and links stay inside the app or the system" c_links
check 11 "notices, and the sources are public" c_licences
check 12 "dmg holds this app" c_dmg
if [ -n "$NOTARIZED" ]; then
    check 13 "Developer ID, hardened runtime, timestamp on every binary" c_notarized
    check 14 "Gatekeeper accepts, tickets stapled" c_gatekeeper
fi

if [ -n "$BASELINE" ]; then
    echo
    echo "Compared with $BASELINE (report only):"
    python3 -I - "${BASELINE%/}" "$APP" <<'PY'
import os, plistlib, re, sys

def normal(name):
    name = re.sub(r'\.[0-9a-f]{16,32}\.', '.*.', name)
    return re.sub(r'-[A-Za-z0-9_-]{8}\.(js|css|svg|png|gif|wasm|mp3|wav|cur)$', r'-*.\1', name)

def files(app):
    return {normal(os.path.relpath(os.path.join(t, n), app)) for t, _, names in os.walk(app) for n in names}

def embedded(app):
    with open(os.path.join(app, 'Contents/MacOS/ThingEdu'), 'rb') as f:
        data = f.read()
    ext = rb'\.(?:html|js|css|svg|png|gif|ico|json|wasm|task|mp3|wav|cur)'
    found = re.findall(rb'(?=(/(?:editor|assets|thingblock-resource)/[A-Za-z0-9_@.\-/]*?' + ext + rb'(?![A-Za-z0-9_])))', data)
    names = {normal(m.decode()) for m in found}
    # "/assets/x" also matches inside "/editor/assets/x".
    return {n for n in names if not (n.startswith('/assets/') and '/editor' + n in names)}

def keys(app):
    with open(os.path.join(app, 'Contents/Info.plist'), 'rb') as f:
        return set(plistlib.load(f))

old, new = sys.argv[1], sys.argv[2]
for title, read in (('files', files), ('frontend files inside the program', embedded), ('Info.plist keys', keys)):
    gone = sorted(read(old) - read(new))
    print('  %s in the old app and not in this one: %d' % (title, len(gone)))
    groups = {}
    for name in gone:
        groups.setdefault('/'.join(name.split('/')[:4]), []).append(name)
    for group, members in list(sorted(groups.items()))[:30]:
        print('    ' + (members[0] if len(members) == 1 else '%s/... (%d)' % (group, len(members))))
    if len(groups) > 30:
        print('    and %d more groups' % (len(groups) - 30))
PY
fi

echo
echo "check-bundle: $passed passed, $failed failed, $skipped skipped"
[ "$failed" = 0 ]
