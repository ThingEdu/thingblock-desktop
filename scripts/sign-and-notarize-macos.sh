#!/usr/bin/env bash
# Turn a built ThingEdu.app into a dmg that opens on another Mac: Developer ID signature, hardened
# runtime, Apple notarization, stapled ticket. The input app is not modified.
#   scripts/sign-and-notarize-macos.sh --app <ThingEdu.app> --out <file.dmg> [--work <dir>] [--dry-run]
# Identity: THINGEDU_SIGN_IDENTITY, else the only "Developer ID Application" in the keychain.
# Notary credentials, never stored in this repo, one of:
#   NOTARY_PROFILE                              keychain profile made by `notarytool store-credentials`
#   ASC_KEY_PATH, ASC_KEY_ID, ASC_ISSUER_ID     App Store Connect API key (.p8 file)
# --dry-run signs ad-hoc and stops before Apple: it tests the signing steps without a certificate;
# the result must not be handed out.
# See scripts/macos-signing.md.
set -euo pipefail
usage() { echo "usage: $0 --app <ThingEdu.app> --out <file.dmg> [--work <dir>] [--dry-run]" >&2; exit 2; }
APP="" OUT="" WORK="" DRY=""
while [ $# -gt 0 ]; do
    case "$1" in
        --app) APP="${2:-}"; shift 2 || usage ;;
        --out) OUT="${2:-}"; shift 2 || usage ;;
        --work) WORK="${2:-}"; shift 2 || usage ;;
        --dry-run) DRY=1; shift ;;
        *) usage ;;
    esac
done
[ -d "$APP/Contents" ] && [ -n "$OUT" ] || usage
[ ! -e "$OUT" ] || { echo "sign: $OUT exists already" >&2; exit 1; }
SCRIPTS="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

if [ -n "$DRY" ]; then
    IDENTITY="-"
else
    IDENTITY="${THINGEDU_SIGN_IDENTITY:-}"
    if [ -z "$IDENTITY" ]; then
        found="$(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application: .*\)"/\1/p')"
        [ -n "$found" ] && [ "$(wc -l <<< "$found")" -eq 1 ] \
            || { echo "sign: set THINGEDU_SIGN_IDENTITY (no, or more than one, Developer ID Application identity)" >&2; exit 1; }
        IDENTITY="$found"
    fi
    if [ -n "${NOTARY_PROFILE:-}" ]; then
        AUTH=(--keychain-profile "$NOTARY_PROFILE")
    elif [ -n "${ASC_KEY_PATH:-}" ] && [ -n "${ASC_KEY_ID:-}" ] && [ -n "${ASC_ISSUER_ID:-}" ]; then
        AUTH=(--key "$ASC_KEY_PATH" --key-id "$ASC_KEY_ID" --issuer "$ASC_ISSUER_ID")
    else
        echo "sign: no notary credentials (NOTARY_PROFILE, or ASC_KEY_PATH, ASC_KEY_ID, ASC_ISSUER_ID)" >&2
        exit 1
    fi
    # Fail on bad credentials now, not after minutes of signing.
    xcrun notarytool history "${AUTH[@]}" > /dev/null
fi

[ -n "$WORK" ] || WORK="$(dirname "$OUT")/sign-work"
mkdir -p "$WORK" "$(dirname "$OUT")"
STAGE="$WORK/stage"
rm -rf "$STAGE" "$WORK/app.zip"
mkdir -p "$STAGE"
SIGNED="$STAGE/ThingEdu.app"
ditto "$APP" "$SIGNED"

echo "sign: signing"
python3 -I "$SCRIPTS/macos_sign.py" "$SIGNED" "$IDENTITY"

notarize() { # file, label
    local result id status
    echo "sign: notarizing $2"
    result="$WORK/notary-$2.json"
    xcrun notarytool submit "$1" "${AUTH[@]}" --wait --output-format json > "$result" || true
    id="$(plutil -extract id raw -o - "$result" 2>/dev/null || true)"
    status="$(plutil -extract status raw -o - "$result" 2>/dev/null || true)"
    echo "sign: $2 submission ${id:-none}: ${status:-no answer}"
    [ -z "$id" ] || xcrun notarytool log "$id" "${AUTH[@]}" "$WORK/notary-$2-log.json" > /dev/null || true
    [ "$status" = Accepted ] || { echo "sign: not accepted, see $WORK/notary-$2*.json" >&2; exit 1; }
}

# The app gets its own ticket, so that a copy dragged out of the dmg opens without a network.
if [ -z "$DRY" ]; then
    ditto -c -k --keepParent "$SIGNED" "$WORK/app.zip"
    notarize "$WORK/app.zip" app
    xcrun stapler staple "$SIGNED"
    rm -f "$WORK/app.zip"
fi

ln -s /Applications "$STAGE/Applications"
hdiutil create -volname ThingEdu -srcfolder "$STAGE" -fs HFS+ -format UDZO -quiet "$OUT"

if [ -n "$DRY" ]; then
    codesign --force --sign - --timestamp=none "$OUT"
    echo "sign: DRY RUN done (ad-hoc, not notarized, do not hand out): $OUT"
    exit 0
fi
codesign --force --sign "$IDENTITY" --timestamp "$OUT"
notarize "$OUT" dmg
xcrun stapler staple "$OUT"

codesign --verify --deep --strict "$SIGNED"
xcrun stapler validate "$SIGNED"
xcrun stapler validate "$OUT"
spctl --assess --type execute -vv "$SIGNED"
spctl --assess --type open --context context:primary-signature -vv "$OUT"
# What a downloaded file looks like to Gatekeeper.
rm -rf "$WORK/quarantine"
mkdir -p "$WORK/quarantine"
ditto "$SIGNED" "$WORK/quarantine/ThingEdu.app"
xattr -r -w com.apple.quarantine "0081;$(printf %x "$(date +%s)");Safari;" "$WORK/quarantine/ThingEdu.app"
spctl --assess --type execute -vv "$WORK/quarantine/ThingEdu.app"
rm -rf "$WORK/quarantine"

shasum -a 256 "$OUT" | sed "s|  .*/|  |" > "${OUT%.dmg}.sha256"
echo "sign: done: $OUT"
echo "sign: now run scripts/check-bundle.sh \"$SIGNED\" \"$OUT\" --notarized"
