#!/usr/bin/env bash
# Stage the shell UI (home screen), the built editor and the thingblock-resource
# pack into frontend/, the directory tauri.conf.json points frontendDist at. Runs
# after build:editor and build:shell-ui (it consumes their output). Layout:
#   frontend/index.html, assets/   home screen (shell-ui)
#   frontend/editor/               the editor, opened in its own window
#   frontend/thingblock-resource/  the resource pack, absolute base kept macOS + Linux path; Windows uses
# stage-frontend.ps1.
#
# The pack ships inside the frontend so the editor reads it from its own origin.
# On Windows the webview is Chromium, which gates cross-address-space requests
# into loopback: reaching the link's own /resources route over HTTP is blocked
# there. The pack is staged a second time under src-tauri/resources/ for the link
# itself (compile lib resolution, a filesystem read) — different consumers, same
# build output.
set -euo pipefail

DESKTOP_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
EDITOR_DIR="$(cd "$DESKTOP_DIR/../thingblock-editor" && pwd)"

FRONTEND_DIR="$DESKTOP_DIR/frontend"
EDITOR_BUILD="$EDITOR_DIR/apps/thingblock/dist"
RESOURCE_PACK="$EDITOR_DIR/packages/thingblock-resource/dist/thingblock-resource"
SHELL_UI_BUILD="$DESKTOP_DIR/shell-ui/dist"

if [ ! -d "$SHELL_UI_BUILD" ]; then
    echo "stage-frontend: no shell UI build at $SHELL_UI_BUILD; run build:shell-ui first" >&2
    exit 1
fi

if [ ! -d "$EDITOR_BUILD" ]; then
    echo "stage-frontend: no editor build at $EDITOR_BUILD; run build:editor first" >&2
    exit 1
fi
if [ ! -d "$RESOURCE_PACK" ]; then
    echo "stage-frontend: no resource pack at $RESOURCE_PACK; run stage:sidecar first" >&2
    exit 1
fi

"$DESKTOP_DIR/scripts/check-components.sh" editor

echo "Staging shell UI..."
rm -rf "$FRONTEND_DIR"
cp -R "$SHELL_UI_BUILD" "$FRONTEND_DIR"

echo "Staging editor build..."
cp -R "$EDITOR_BUILD" "$FRONTEND_DIR/editor"

echo "Staging thingblock-resource pack into the frontend..."
cp -R "$RESOURCE_PACK" "$FRONTEND_DIR/thingblock-resource"

# The editor window loads editor/index.html, so its assets must be addressed under /editor/. A build
# made without --base=/editor/ (see build:editor) shows a blank window.
INDEX="$FRONTEND_DIR/editor/index.html"
if ! grep -q '"/editor/assets/' "$INDEX" || grep -qE '(src|href)="/assets/' "$INDEX"; then
    echo "stage-frontend: $INDEX does not load its assets from /editor/assets/; build the editor with --base=/editor/" >&2
    exit 1
fi

# The editor reads its pack base from this global (see the editor's
# link-controller.js). Injected into the staged copy rather than built into the
# editor itself, so the editor artifact stays host-agnostic and reusable against a
# cloud backend. The inline script runs before the deferred bundle.
echo "Injecting the resource base..."
if ! grep -q '</head>' "$INDEX"; then
    echo "stage-frontend: no </head> in $INDEX; cannot inject the resource base" >&2
    exit 1
fi
sed 's|</head>|<script>globalThis.__THINGBLOCK_RESOURCE_BASE__="/thingblock-resource";</script></head>|' \
    "$INDEX" > "$INDEX.tmp"
mv "$INDEX.tmp" "$INDEX"

echo "Frontend staged."
