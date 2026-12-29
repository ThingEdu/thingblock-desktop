# Agent Guide: thingblock-desktop

## What this is

`thingblock-desktop` is the **Tauri (Rust) desktop shell** that packages the two existing
ThingBlock projects into one installable app:

- **`thingblock-editor`** — the web editor UI, rendered in the Tauri webview.
- **`thingblock-link`** — the local Rust helper (WebSocket server + `arduino-cli` gRPC client)
  that compiles and flashes firmware. It runs as a **bundled sidecar process**, not as a library.

The webview loads the editor and talks to the link helper over WebSocket on `ws://localhost:3030`
— exactly the contract the editor already uses in browser mode. The desktop shell adds **no new
protocol**; it just bundles both halves, spawns the sidecar on launch, and gives users a single
double-click install instead of "run the helper, then open the web editor."

**This repo stays small.** It is the shell and the glue: window setup, sidecar lifecycle, bundler
config. It does **not** vendor the editor or the link source — see the layout below.

## How the three repos relate

The three are independent git repos checked out as siblings on disk:

```text
<parent>/
├── thingblock-editor/   # web UI (npm monorepo)
├── thingblock-link/     # Rust WS helper binary (built as a sidecar)
└── thingblock-desktop/  # THIS repo — Tauri shell
```

`thingblock-desktop` reaches out to the siblings rather than embedding them:

- The **editor** is consumed as a built frontend: dev points at its Vite dev server
  (`http://localhost:8601`), release points at `frontend/` — a staged copy of its production build
  (`thingblock-editor/apps/thingblock/dist`, built by `build:editor` with `--base=/editor/`; after
  `npm ci`, run `npm run build:libs` in the editor checkout once) that this repo owns (see "The frontend
  contract"). `frontendDist` points at the staged copy, never at the editor's build directly.
- The **link** is consumed as a **prebuilt sidecar binary**: `cargo build --release` in the link
  repo, then its binary is staged into `src-tauri/binaries/` (bundled via Tauri `externalBin`).
  Its runtime data — the `thingblock-resource/` pack, the host-platform `arduino-cli`, and the
  arduino config seed (`arduino-cli.yaml` + a `data/` bundle with the `arduino:avr` core
  pre-installed, under `resources/arduino/`, mirroring the link repo's `scripts/bundle-data.sh`)
  — is staged into `src-tauri/resources/` (`arduino-cli` under `resources/bin/`, a directory
  resource so the Tauri `resources` map is identical on every platform) and bundled via Tauri
  `resources`. The
  resource **pack is produced by the editor** workspace `@thingblock/thingblock-resource` and staged
  from its `dist/thingblock-resource/` output — the link repo's own copy is a gitignored dev
  convenience, not the source of truth. `scripts/stage-sidecar.sh` (macOS/Linux) and
  `scripts/stage-sidecar.ps1` (Windows) do the staging; `beforeBuildCommand`/`beforeDevCommand` run
  the right one automatically.

The editor and the link are pinned by commit in `components.lock.json`; `scripts/check-components.sh`
stops `stage-sidecar.sh`, `stage-frontend.sh` and `build-macos.sh` when a sibling is at another commit
or has uncommitted changes. To build something else on purpose, change the SHA there. The Windows
scripts (`*.ps1`) do not check yet.

`scripts/check-bundle.sh` checks the finished macOS app and dmg (what is inside, hosts, signatures,
notices, pushed sources); `build-macos.sh` runs it. A new file the app cannot do without belongs in it.

Do not copy editor or link source into this repo, and do not add them as git submodules. They are
released independently; this shell pins to built artifacts.

## The link contract (don't drift from it)

- The sidecar is spawned with `--port 3030` (the link's default WS port). The webview connects to
  `ws://localhost:3030`. If this port ever changes, it must change on both sides in lockstep — it
  is a contract with the editor, not a local detail.
- On Windows the webview is Chromium (WebView2), so the editor's HTTP calls into the link
  (`/resources`, `/api/…`) are cross-address-space: the frontend is served from
  `http://tauri.localhost`, a scheme-intercepted response with no source IP, which Chromium scores
  as more public than loopback. `additionalBrowserArgs` in `tauri.conf.json` disables those checks
  (`LocalNetworkAccessChecks` is the Chromium 142 permission gate; the two `PrivateNetworkAccess*`
  names are its preflight-based predecessor). WebSockets are not gated, which is why the WS pipe
  works while resource loading fails. Two constraints when editing that string: setting it replaces
  wry's entire default arg string, so the three `ms*` names must stay; and it belongs in
  `tauri.conf.json`, not `tauri.windows.conf.json`, because platform configs merge by RFC 7386 and
  a `windows` array there would replace the whole window definition.
- The resource packs no longer travel over that HTTP route: `stage-frontend` ships them **inside the
  frontend**, so the editor reads them from its own origin and no address-space check applies (see
  "The frontend contract"). The remaining cross-origin call is `GET /api/platforms/{id}`
  (`getPlatformStatus`, the core-install flow). Move that read onto the WS envelope and the
  `additionalBrowserArgs` flag can come out — which it eventually must, since Microsoft intends to
  remove it once `CoreWebView2PermissionKind` gains LNA values.
- The link resolves its `thingblock-resource/` pack and `arduino-cli` from paths we pass it
  (`--resource-root`, `--arduino-cli`). The shell resolves both from `BaseDirectory::Resource` and
  passes them on spawn, so the link finds the bundled copies instead of its compile-time dev paths.
  Without `--arduino-cli`, the link falls back to its in-tree `arduino-cli-binaries/`, which only
  exists on a dev checkout — so a packaged build must always pass it.
- The link's arduino-cli daemon runs against `arduino-cli.yaml` + a `data/` bundle in the dir we
  pass as `--config-dir` (without it, the link falls back to its compile-time crate root — dev
  only, same as `--arduino-cli`). arduino-cli **writes** into that dir (downloads, on-demand core
  installs), and the Tauri resource dir is read-only when installed, so the shell seeds a writable
  per-user copy under `local_data_dir()/ThingBlock` (e.g. `%LOCALAPPDATA%\ThingBlock` on Windows)
  and passes that: the yaml is overwritten every launch, the `data/` bundle (~260 MB, avr core
  pre-installed) is copied only when absent. The dir is deliberately short — the esp32 GCC
  toolchains resolve C++ multilib headers through include paths deep enough that a longer base
  (like the app's `com.thingblock.desktop` data dir) exceeds Windows' 260-char MAX_PATH and breaks
  compiles with `bits/c++config.h: No such file or directory`. The seed
  copy and sidecar spawn run on a background task so first launch doesn't block window creation.
- The link owns its own tray icon and event loop as a standalone helper. When run as a sidecar it
  is a separate process from the Tauri window; that is expected.
- On macOS the sidecar is started through a symlink under `local_data_dir()/ThingBlock/` that
  points at the bundled binary (`link_launcher.rs`), not from `Contents/MacOS/` directly.
  LaunchServices files a process started from inside the bundle under the app's bundle id, and
  then `tell application id "com.thingblock.desktop" to quit` (what log out / shut down send) can
  reach the helper instead of the app. `scripts/check-quit-clean.sh` fails when more than one
  app is registered under the bundle id. If the sidecar dies while the app runs it is restarted
  once; a second death in a row (within 60 s of running) shows an error box instead of looping.
- On window close, the shell requests a graceful sidecar shutdown by writing to its stdin (content
  is irrelevant — any stdin activity is the signal) and waits briefly for it to exit before falling
  back to a hard kill. This rides stdin rather than the WS server so it keeps working even if the
  server is unhealthy, and behaves identically across Linux/macOS/Windows unlike an OS signal. See
  `watch_stdin_for_shutdown` in the link repo's `src/ui/tray.rs`.

## The frontend contract (don't drift from it)

- `scripts/stage-frontend.{sh,ps1}` assembles `frontend/` (gitignored): the shell UI's build
  (`shell-ui/dist`, the home screen) at the root, the editor's production build under `editor/`,
  and the `thingblock-resource` pack in `thingblock-resource/`, so the packs are served from the
  editor's **own origin** — no CORS, no address-space check, on any platform. It runs *after*
  `build:editor` and `build:shell-ui` in `beforeBuildCommand`, because it consumes their output.
- Two windows, both created by the shell: `home` (declared in `tauri.conf.json`, loads
  `index.html`) and `editor` (created by the `open_editor` command, loads `editor/index.html`; in
  `tauri dev` it loads the editor dev server on 8601). Home hides while the editor is open and
  returns when it closes; closing home ends the app. Every webview command is listed in
  `build.rs` and granted per window in `capabilities/home.json` / `capabilities/editor.json` —
  a new command must be added to both places, and home must never get file or dialog access.
- Quitting: the standard Quit menu entry (Cmd+Q) ends a macOS app straight from the system (tao
  only implements `applicationWillTerminate`), so `ExitRequested` never fires and cannot be
  prevented. `windows::install_menu` therefore swaps it for our own Quit entry that goes through
  `request_quit` (unsaved-work question, then sidecar stop), the same path as closing the home
  window. `RunEvent::Exit` stops the sidecar as well, for exits we cannot intercept (Dock > Quit,
  log out). The link quits when its stdin closes, so it also goes when the shell is killed.
  `scripts/check-quit-clean.sh <ThingBlock.app>` quits the packaged app four ways, five times each,
  and checks nothing is left (macOS, opens real windows).
- A native window close never runs the editor's `beforeunload` guard, so every way out of the
  programming window (close button, quit, sign-out, another account's sign-in) goes through
  `windows::close_editor_with_guard` and `unsaved_question.rs`: the guard is run in the page
  (`ask_guard.js`), then the "Save changes?" box is drawn in it (`unsaved_question.js`). Save is
  the editor's `window.__thingblockHost.save()`, and only its `"saved"` closes; without it the box
  has two buttons. The page answers with `editor_close_answer { question, answer }`; an old number
  is ignored. A page that does not answer within 5 s gets the system's two button question, so it
  is never closed by itself. One question at a time: a second request shows the window again and
  gets the same answer. A project opened from the home screen is asked about by the page. Links that leave the app origin open in the system browser
  (`navigation::decide`); they never replace an app page or open an app window.
- `shell-ui/` is the home screen: Vite + React 18 + TypeScript, tested with Vitest + Testing
  Library (`npm run test:shell-ui`, `invoke` mocked). It never imports editor code.
- Never stage into the editor's own tree. `thingblock-editor` is a backend-agnostic client that also
  fronts the cloud service; a pack baked into its build would make the pack editor-versioned instead
  of service-versioned and leave desktop-only bytes in an artifact meant to be reused. This repo
  owning `frontend/` is what keeps that boundary.
- The editor learns the pack base from `globalThis.__THINGBLOCK_RESOURCE_BASE__`, injected into the
  staged `index.html` by the staging script (the editor's `link-controller.js` reads it and passes it
  to `LinkClient` as `resourceBase`). Injected into the staged copy, not built into the editor, for
  the same reason. Unset in dev — `beforeDevCommand` does no frontend staging, so dev falls back to
  the link's own `/resources` route, which works there because the dev origin
  (`http://localhost:8601`) is itself loopback.

## Thing Remote (`shell-ui/src/remote/`)

The home window talks to the link's `/ws/ble` itself (`ws://127.0.0.1:3030/ws/ble`, the one socket
its CSP allows). A robot keeps its last motor command and its firmware does not stop on
disconnect, so **every new way of taking the controls away must call `stopRobots()` / `halt()`
first**, and have a test in `RemoteScreen.test.tsx`. The shell asks for a stop with
`shell://remote-stop` (`src-tauri/src/remote_stop.rs`): before a quit (it waits for
`remote_stopped`), on focus loss and on menu tracking (macOS). A frozen or crashed page cannot stop
anything. Tests use `src/test/fakeLink.ts`; they never touch Bluetooth.

## Device service (ThingEdges, child process)

`src-tauri/src/device_service/`: the shell starts the ThingEdges service with `--control stdio`, reads
`ready.profile` (test build: `test`, release build: `release`; anything else stops it), passes the
Rogo keys only in `local.properties` (mode 0600) in the child's working directory, its private data
dir, deleted at `ready`, when a start fails, and at the next launch (never in its environment, which a
process listing shows, never on the command line, never logged or traced; source order:
the shell's environment, then a valid user file, then the bundled defaults, see "Keys" below), hands the typed password over once after an
adult sign-in, asks for `local_token` (replace:true) after every service sign-in, reads
`/v1/devices` + `/v1/states` + `/v1/info` (location name) with it and switches power with
`POST /v1/devices/{id}/control` (no pairing code in the shell; reads wait 15 s, a command 30 s; a 401
is retried once with a new token; only for the adult the service is signed in as), signs the service out
whenever the shell has no session, and stops it on every quit path (stdin closed, 10 s, SIGTERM, 3 s,
SIGKILL). The package is pinned in `components.lock.json`, staged by `scripts/stage-device-service.sh`
and checked against `MANIFEST.sha256` at start-up. Build: `scripts/build-macos.sh --profile test|release`.

### Keys (the Rogo key set of the device service)

The repository holds no key. A build can embed the team's key set so the Thiết bị tile works with no
manual file: `scripts/build-macos.sh --profile test|release --keys-file <file outside the repo>` (no environment
variable adds keys; on the build Mac `~/.config/rogo/thingedu_production`, lines `APP_KEY=` and
`APP_SECRET=`). `scripts/write-default-env.py` writes `device-service/default.env` into the STAGED
package (`THINGEDGES_APP_ID`, `THINGEDGES_APP_SECRET`, `THINGEDGES_PRODUCTION=true`) before the manifest
is made, so `MANIFEST.sha256` covers it; the build prints only the first 6 and last 4 characters of the app
key. Both profiles use the same production Rogo key set (test accounts exist only on Rogo production).
Without `--keys-file` the build is unkeyed and says so (`NO KEYS EMBEDDED`): the tile stays hidden unless
the user has a `device-service.env`.

At run time (`Keys::resolve`): the shell's environment (both names) > the user's
`~/Library/Application Support/com.thingblock.desktop/device-service.env` when it is a plain file of this user
that nobody else can read and has both keys (it WINS) > the bundled `default.env`. A user file that is loose,
a symlink or without keys is refused, noted in the trace ("keys: the user file was refused", never a value),
and the bundled defaults are used. The trace names only the source word (`environment`, `user_file`,
`bundled`, `none`).

**A keyed dmg/.app contains an app secret** (readable by anyone who can read the app): for the team only,
never published, and `build-macos.sh` names its dmg `*-keyed.dmg`. The build runs
`scripts/check-bundle-keys.sh` itself and fails when the key set is not in exactly one file of the bundle
(`default.env`), or an unkeyed build has one. Never in git: `.gitignore` covers `*.env`, and
the test `no_key_material_is_tracked_in_git` fails on a tracked env file, a key-like assignment, or any value of
the local keys file.

### Diagnosing the device service on a real account

Opt-in, off by default: set `THINGEDU_DEVICE_TRACE=1` in the environment of the app, or create the
empty file `device-service-trace.flag` in the app data dir
(`~/Library/Application Support/com.thingblock.desktop/`). The shell then writes
`device-service-trace.log` there (mode 0600, cut past 1 MiB): the command names and request numbers
sent (`> sign_in req=7`), the replies and events reduced to `ok`, `error`, `rogo_status`, `signed_in`,
`same_account`, the ThingEdu state/code, back-off seconds (`< reply cmd=sign_in req=7 ok=yes
signed_in=yes thingedu_state=opening`), every `sign_out` the shell sends with its reason
(`shell_logout`, `reconcile`, `owed`, `other_account`), and the reconcile decisions in fixed words. It also holds how long each step of getting the kept session back
took (`restore: …`, `refresh: …`, milliseconds) the service's `control ack status=` numbers, and whether a command was confirmed by reading the
device back.
Never a password, token, code, e-mail (not even the local part), name or account id: the fields are
whitelisted in `device_service/trace.rs` and tested. Turn it off by deleting the flag file.

## Names (ThingEdu app, ThingBlock tool)

The app's product name and the home window title are **ThingEdu** (`productName`, so the bundle is
`ThingEdu.app` and the dmg `ThingEdu_<ver>_<arch>.dmg`); **ThingBlock** stays the name of the
programming tile and of the editor window. The macOS executable is `Contents/MacOS/ThingEdu`
(`mainBinaryName`, the process name; it was `ThingBlock` until 12/12, the likely source of the
"ThingBlock" in the local-network prompt, to be confirmed on screen). `check-quit-clean.sh` reads
the executable name from `Info.plist`, so it follows; anything else that matches the old process
name must change. Deliberately unchanged: the bundle identifier `com.thingblock.desktop`
(single-instance lock, app data dir, `tell application id` quit path), the Keychain service
`vn.thingedu.thingblock` and the link data dir `local_data_dir()/ThingBlock`.

## Editor language

The editor reads its language from `localStorage` key `thingblock.locale` (then the browser's); both
windows share the app's origin. The home screen's language is the only source: `shell-ui/src/i18n`
writes that key at every start and at every choice, also when the language in use is chosen again, so
a different value left in the editor is replaced. The ThingBlock-specific strings stay English until
T-384 (E2). The system menu has a "Ngôn ngữ" entry
(`src-tauri/src/language_menu.rs`): a click sends `shell://language` to the home window, which owns
the choice and answers with `home_language`; the menu words and marks follow that call.

## Shell UI (direction A)

Every screen of the home window is built from `shell-ui/src/ui/` (tokens, components, icons);
`styles.css` only sizes the page. All texts are in `shell-ui/src/i18n` in both languages. The
sign-in steps change the card beside the tiles; Devices and Account replace the window body and
have `‹` (Esc). The Devices screen switches power and brightness (no colour), renames devices and
channels, moves a device to a group, deletes it and adds a Bluetooth Mesh device (see "Changing
devices"), reads the list again after a command and every 5 s while it or the home page is on screen,
and shows nothing the service does not say (no online/offline). Automated tests never send a command to a real device: the fake service
in `device_service/tests.rs`, or the package in `--demo`. Smallest window 900x600: no horizontal
scroll, only Devices scrolls vertically.

## Changing devices (`device_service/admin.rs`, `pairing.rs`)

- The service only knows that a Rogo account is signed in; who is at the computer is the shell's
  question. Every command that changes something goes through `DeviceService::request_if`, whose
  check runs with the service's stdin already in hand: adult, same account as when the button was
  pressed. A new command of this kind must use it, be granted to `home` only, and get the tests of
  `device_service/tests/` (wrong account, account changing between press and send).
- Renaming has one switch (`admin::RENAME_AVAILABLE`); the screens learn it from
  `shell_capabilities.deviceRename`. Turn it off if a service would send more than the changed label
  (F107). Never rename on a real account without comparing the server record before and after.
- A `409` of `control` is a command replaced by a newer one: dropped, never shown. A `200` with
  `confirmed:false` is not success: "Chưa xác nhận" on the screen, `no_answer` to the blocks.
- Delete needs `confirm` from the screen and again in the line; the controller is refused. So does
  `pair_select`, because the service writes the device to the controller as soon as it has
  identified it.
- A device being added is cancelled on: closing the box, a reload of the home page, sign-out,
  another account, another location, quit. A new way out must cancel too.
- `no_answer` means the outcome is unknown: read the list again and claim nothing.
- The pinned package in demo mode runs the same lines: `cargo test real_package_demo -- --ignored`
  with `THINGEDU_DEVICE_SERVICE_DIR`. Never try these commands against a real account without the
  owner asking.

### Confirmation policy

The service takes `THINGEDGES_CONFIRM_POLICY`. The shell sends `readback`, or `delivered_if_online`
when `device-service-delivered-if-online.flag` exists in the app data dir (read at each start of the
service). Change it for a real account only when the owner asks.

## Way back from the editor

`src-tauri/src/editor_back.js` is injected into the editor window (`initialization_script`): a 32 px
shell-owned "Màn chính"/"Home" button in the empty right part of the editor's menu bar, left of the
Settings menu (fixed, `top: 10px; right: 128px`). Its first line sets `window.__THINGEDU_SHELL__`,
which the editor may read; an editor that draws its own button sets
`data-thingedu-back="editor"` on `<html>` and gets none from the shell. It calls one command, `show_home_window`, granted to
`capabilities/editor.json` only (the command also refuses any window but the editor). The editor
code is untouched. The editor window is at least 1024 wide, the width its own layout
needs. Check it on screen whenever the editor's menu bar changes (1024x600 and 1280x800,
text at 200%): it must not cover a control.

## Sign-in (home window only)

- `src-tauri/src/identity/` holds the whole sign-in: `client` (the account service API), `store`
  (Keychain / Credential Manager, service `vn.thingedu.thingblock`, account = `sub`; the item is one
  JSON blob: refresh token, `refreshRetryWindowSec`, first-send time of an unanswered refresh; plus a
  profile file with `{sub, kind, displayName}`. The session is always kept; no "Ghi nhớ tôi"), `commands` (the `identity_*`
  webview commands and the `identity://changed` event) and `mod` (session, refresh, offline).
  Tokens never reach the webview. The app is a **public client**: no secret, no
  `Authorization: Client`, no `clientIp`; `client` is `thingblock-desktop/<version>`; every call is
  made from Rust (the service's public door allows no browser origin).
- `PublicState.email` is an adult's own address, for the account screen and to fill the sign-in box
  after a session ran out. In that case it is kept in memory only (the profile file is already
  gone), forgotten at sign-out or the next sign-in, and left out of the `Debug` form.
- `identity_*` commands are granted to the `home` window only (`capabilities/home.json`); the editor
  window cannot call them. Do not add them to `editor.json`.
- While the kept session is read the screen waits; after a few seconds it says that macOS may be
  asking for the Keychain password and offers "Đăng nhập lại" (`identity_restore_skip`). Nothing is
  removed; a sign-in made then is kept for this run only if the store still does not answer.
- A refresh whose answer may have been lost is sent again with the SAME token at 2, 8, 30, 75 s after
  the first send (`identity/refresh.rs`), never at or after first send + window - 5 s; then the session
  is dropped (`refresh_uncertain`). Only a 503 with the service's `UNAVAILABLE` envelope counts as
  "not rotated". Do not add any HTTP-level retry of a POST (`ApiClient` keeps no idle connections).
- Server pair: `THINGEDU_PROFILE=test|release` (or both `THINGEDU_API_BASE` and `THINGEDU_WEB_BASE`)
  at build time. `src/pair.rs` is shared with `build.rs`, which fails the build for a mixed pair
  (test API + real Notebook or the reverse). test = `tn-api-test.bapbean.com` + `tn-test.bapbean.com`;
  release = `id.thing.ai.vn` + `notebook.thing.ai.vn`. Never mix them. `capabilities.pair` reports it.
- Addresses are fixed at build time: `THINGEDU_API_BASE` (the service's **public door**, https) and
  `THINGEDU_WEB_BASE` (Thing Notebook, for "Tạo tài khoản" and "Vào lớp bằng mã lớp"). Unset means
  nobody can sign in, so no product opens. A release build accepts https addresses only. Debug builds also read both
  from the environment and accept http for this computer. In development with a
  local service, `THINGEDU_DEV_CLIENT_IP_HEADER="CF-Connecting-IP: 127.0.0.1"` makes the app send the
  header that the real proxy would add; it exists in debug builds only (compiled out with
  `#[cfg(debug_assertions)]`) and only applies to a service on this computer. A release build
  never sends it.
- The front page also asks whether the service answers (`identity_server_reachable`, a GET with no
  account: any answer counts except a gateway status): while it does not, it says there is no
  network and locks the sign-in, asking again every 10 s. The devices strip there follows
  `devicesBundled`, not whether the device service is running.
- The home page carries a strict Content-Security-Policy as a `<meta>` tag (`shell-ui/index.html`);
  keep inline scripts and inline styles out of `shell-ui`.
- Tests: `cargo test` (mock HTTP server, fake secret store). Against a real local service:
  `cargo test live_ -- --ignored` (see the test's doc comment). `cargo test real_keychain -- --ignored`
  touches the real macOS login Keychain.

## Devices and saved projects in the programming window (ADR-11, ADR-12)

- The editor window has no token and no server address. It calls `editor_devices_*` and `cloud_*`
  (`capabilities/editor.json` only); the home window calls `devices_program` and `projects_*`.
- The command names and shapes are the editor's contract (`apps/thingblock/src/lib/devices/shell-bridge.ts`
  and `lib/project/cloud-bridge.ts`). Check what the shell returns against the editor's own tests:
  `SHELL_CONTRACT_DIR=<dir> SHELL_CLOUD_CONTRACT_DIR=<dir2> cargo test` writes the JSON files, then run
  `vitest run test/contract/shell-devices` and `test/contract/shell-cloud` in the editor with the same
  variables.
- Every limit on device commands is in Rust (`device_service/editor.rs`, `pacer.rs`), because the page
  loads code from board packs. `editor_devices_control` is answered in the invoke handler itself, so
  that a stop sent after it can never be overtaken.
- One "open this next" intent (`editor_intent.rs`), taken once, by its own kind, by its own account.
- A programming window belongs to the account it was opened for (`windows::EditorOwner`). Another
  account never uses it: it is closed after its unsaved-work question, and until then its cloud and
  device commands are refused.
- A busy save (`503` with `Retry-After`) is sent exactly once more. Nothing else is sent again.

## Build, run, lint

Standard Rust toolchain (edition 2024) for the shell; npm for the Tauri CLI and frontend glue.

```sh
npm run tauri dev        # run the desktop app against the editor dev server + link sidecar
npm run dist             # production installer (= tauri build): stages sidecar, builds the editor
npm run dist:debug       # faster unoptimized bundle for local testing
npm run test:shell-ui    # unit tests of the home screen
cargo fmt --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

`dev`/`dist` run `stage:sidecar` and the editor build automatically (via
`beforeDevCommand`/`beforeBuildCommand`). Installers land in
`src-tauri/target/release/bundle/<format>/` (Linux: deb, rpm).

On a low-RAM machine the link's release build can be OOM-killed at full parallelism; prefix commands
with `CARGO_BUILD_JOBS=2` to cap it.

Only the **host platform** is staged (one ~36 MB `arduino-cli`, plus the ~320 MB arduino config
seed — its `core install arduino:avr` downloads ~50 MB on the first staging run and is skipped
once seeded); cross-platform packaging is a CI concern. Per-platform bundle targets live in `tauri.<platform>.conf.json` (Tauri auto-merges them):
base `tauri.conf.json` is Linux (`deb`/`rpm`), `tauri.macos.conf.json` is `dmg`, and
`tauri.windows.conf.json` is `nsis` plus PowerShell build hooks. Windows builds via
`stage-sidecar.ps1` (the sidecar binary and `arduino-cli` carry `.exe`; `lib.rs` resolves the
`.exe` name under `cfg!(windows)`), so no Git Bash is required on Windows.

CI: `.github/workflows/release.yml` builds macOS (`aarch64-apple-darwin` and
`x86_64-apple-darwin`; neither embeds Rogo keys, and only a `scripts/build-macos.sh` build has the
device service), Windows
(`x86_64-pc-windows-msvc`), and Linux (`x86_64-unknown-linux-gnu` → deb, rpm) on a version
tag (`v*`) and drafts a GitHub Release with the installers (`workflow_dispatch` builds without
releasing and uploads them as artifacts). The Linux job apt-installs webkit2gtk/GTK.
macOS bundles are signed ad-hoc (`signingIdentity: "-"`, no hardened runtime) so the signature seals the
resources and passes `codesign --verify --deep --strict`; without it Gatekeeper reports "is damaged".
There is no Developer ID or notarization yet (Gatekeeper/SmartScreen warnings expected; open with
right-click > Open). `Info.plist` carries the camera, local-network and Bluetooth usage texts.

## Agent defaults

Use these unless the user asks otherwise:

1. Keep changes minimal and scoped to the request. Don't refactor, add features, or restyle code
   you weren't asked to touch.
2. This shell is a standalone app, not a published library — restructure internals freely. The
   contracts to preserve are external: the WS port/protocol with the editor, and the
   sidecar + resource-dir packaging layout the link expects.
3. Comments explain the current code, not its history. If something is counterintuitive, explain
   why it is correct now.
4. Fix root causes, not symptoms. Don't add fallbacks or validation for states that cannot happen.
5. When fixing a bug, add a failing test first, then fix until it and the rest of the suite pass.
6. Surface invalid states explicitly — prefer an explicit `Err`/`panic!` with a useful message
   over silent failure. Log actionable context via `tracing`: `warn!` for recoverable states,
   `error!` for invalid required data.
7. Validate only at boundaries — process spawn/exit of the sidecar, and anything crossing the
   webview IPC. Trust internal code.

## Conventions

- **Commits** follow [Conventional Commits](https://www.conventionalcommits.org/).
- Keep `Cargo.toml` and `package.json` sections in alphabetical order.
- Design docs live in `.agents/docs/` (mirrors the link repo).

## Before submitting changes

- **Scope**: changes confined to the request; nothing extra added.
- **Build clean**: `npm run tauri build` (or at least `cargo build --manifest-path src-tauri/Cargo.toml`).
- **Lint clean**: `cargo clippy ... -D warnings`, `cargo fmt --check`.
- **Docs in sync**: if you change a convention, the WS port, or the packaging layout, update this
  file accordingly.
- **Commit format**: Conventional Commits.

## New app line (`develop-1.0`)

- Branch rule: `develop-1.0` is the long-lived line for the multi-window app; `release/*` season
  branches take bug fixes only and are never merged from `develop-1.0` (cherry-pick fixes the other
  way when needed). Do not push to `master` or `develop-1.0` directly; open a pull request from a
  `feat/*` or `fix/*` branch.
- Commits: `<type>(<scope>): <summary>` followed by `Refs: T-XXX` in the body. No `Co-Authored-By`
  and no AI/tool trailer.
- Working copies live on the external drive: `/Volumes/ExternalSSD/DevData/Workspace/Rogo/`
  (`thingblock-desktop`, `thingblock-editor`, `thingblock-link` as siblings). Keep build outputs
  (`target/`, `node_modules/`) there too.
- A change to a contract (WS port/protocol, packaging layout, the editor-shell bridge) goes through
  a pull request that the whole team (PO, Vinh, Le Ngoc Tuan) can see.
