# Signing and notarizing the macOS app

Distribution is a `.dmg` download (not the Mac App Store), so the app needs a **Developer ID
Application** signature, the hardened runtime, notarization and a stapled ticket.

## Once per build machine

1. A "Developer ID Application" certificate with its private key in the login keychain. Apple lets
   only the **Account Holder** of the developer team create one (the App Store Connect API answers
   403 for other roles). If `security find-identity -v -p codesigning` does not list the imported
   certificate, install the "Developer ID - G2" intermediate from
   <https://www.apple.com/certificateauthority/>.
2. Notary credentials in the keychain, from an App Store Connect API key:
   `xcrun notarytool store-credentials thingedu-notary --key <file.p8> --key-id <id> --issuer <uuid>`

## Every release

    scripts/build-macos.sh --profile release [--keys-file <file>]
    NOTARY_PROFILE=thingedu-notary scripts/sign-and-notarize-macos.sh \
        --app <.../bundle/macos/ThingEdu.app> --out <.../ThingEdu-notarized.dmg>
    scripts/check-bundle.sh <signed app> <dmg> --notarized

The app is notarized and stapled on its own, then again as part of the dmg. Logs from Apple are kept
as `notary-*.json` in the work folder. `--dry-run` signs ad-hoc and stops before Apple.

## What the signing step changes besides signatures

- Every Mach-O is signed, including those under `Resources` and inside jars.
- macOS native libraries in jars that have no arm64 slice are removed (old JNA and jSSC builds).
  They cannot load in this arm64-only app, and the notary service rejects them.
- A binary linked against an SDK older than 10.9 (`arduinoOTA`) gets its SDK field raised to 10.9,
  the oldest the notary service accepts.
- `device-service/MANIFEST.sha256` is regenerated: the app verifies it at start-up.

## Entitlements (`scripts/entitlements-macos/`)

No App Sandbox, so network and serial/USB access need none.

| Signed file | Entitlement | Why |
|---|---|---|
| `ThingEdu` (main app) | `device.bluetooth` | macOS attributes the Bluetooth use of its child processes to the app |
| `ThingEdu` (main app) | `device.camera` | Camera AI blocks in the programming window |
| `thingblock-link` | `device.bluetooth` | uploads to robots over Bluetooth |
| `thingedges-ble-sidecar` (inside a jar) | `device.bluetooth` | scans for and pairs classroom devices |
| Java runtime `java`, `keytool` | `cs.allow-jit` | the JVM compiles code at run time; without it the VM crashes |
| everything else | none | |

Library validation stays on: all bundled libraries are signed by the same team. (Ad-hoc dry runs
turn it off, because ad-hoc code has no team.)

## Known limits

- The AVR toolchain (`avr-gcc`, `avrdude`, ...) is x86_64 only, so compiling for Arduino boards on
  Apple silicon needs Rosetta 2.
- Tools that `arduino-cli` downloads at run time are not part of the notarized app. Files written by
  the app's processes are normally not quarantined, so Gatekeeper does not check them; verify this on
  a second Mac.
