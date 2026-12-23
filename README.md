# thingblock-desktop

The ThingBlock desktop app. It bundles the [thingblock-editor](../thingblock-editor) UI and the
[thingblock-link](../thingblock-link) helper, which compiles and uploads firmware, into one
installable app.

## Branches

- `develop-1.0` is the line for the new app (one app, several windows: home screen + editor).
  Work for it lands here through pull requests from `feat/*` / `fix/*` branches.
- `release/*` are the competition-season builds. They only receive bug fixes.
- A season bug fix is cherry-picked onto `develop-1.0` when it applies there. `develop-1.0` is
  never merged into a season branch.
- `master` is untouched by the `develop-1.0` work.

## Prerequisites

- Rust + Cargo
- Node.js + npm
- `thingblock-editor` and `thingblock-link` cloned next to this repo:

```text
<parent>/
├── thingblock-editor/
├── thingblock-link/
└── thingblock-desktop/
```

## Setup

```sh
npm install
npm --prefix ../thingblock-editor ci
npm --prefix ../thingblock-editor run build:libs
```

The editor app uses the built editor libraries, so rerun `build:libs` after changing any of them.

## Run in dev

```sh
npm run tauri dev
```

The first run downloads the Arduino core (~50 MB); later runs skip it. On a low-RAM machine,
prefix the command with `CARGO_BUILD_JOBS=2` if the build gets killed.

## Build an installer

```sh
npm run dist         # production installer
npm run dist:debug   # faster unoptimized build, for local testing
```

Installers land in `src-tauri/target/release/bundle/<format>/`. Only the host platform is built
locally; release installers for all platforms come from CI.

## macOS app for the team (Apple silicon)

`thingblock-editor` and `thingblock-link` must be next to this repo, at the commits in
`components.lock.json`, with no change to a tracked file.

```sh
npm ci
scripts/build-macos.sh --profile release [--keys-file <file outside the repo>]
```

A release build reinstalls the editor's dependencies (`npm ci`, needs the network), rebuilds its
libraries, the link and the editor, so nothing from an earlier build is packaged. The device-service
package is read from `DEVICE_SERVICE_DIST` (see `scripts/stage-device-service.sh`).

The build ends with `scripts/check-bundle.sh <app> <dmg>` and fails when a check does. It can be run
again by hand, also with `--baseline <older app>` to list what that app had and the new one has not.
The checks are static: open the app from the dmg once before giving it to anyone.

## Lint / format

```sh
cargo fmt --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

## Contributing

See [`AGENTS.md`](AGENTS.md) for conventions and the checklist to run before submitting changes.
