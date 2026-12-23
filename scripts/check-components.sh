#!/usr/bin/env bash
# Refuse to build from a sibling checkout that is not the one pinned in components.lock.json.
#   scripts/check-components.sh editor|link ...
# The sibling must be at the pinned commit with no change to a tracked file: what gets packaged
# has to be what the lock file names (it is also the source the app publishes under the AGPL).
# To build something else on purpose, change the SHA in components.lock.json.
set -euo pipefail

DESKTOP_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
LOCK="$DESKTOP_DIR/components.lock.json"

[ $# -gt 0 ] || { echo "usage: $0 editor|link ..." >&2; exit 2; }

for name in "$@"; do
    read -r sibling pinned < <(python3 -I -c \
        'import json,sys; c=json.load(open(sys.argv[1]))[sys.argv[2]]; print(c["sibling"], c["commit"])' \
        "$LOCK" "$name")
    dir="$DESKTOP_DIR/../$sibling"
    [ -e "$dir/.git" ] || { echo "check-components: no git checkout at $dir" >&2; exit 1; }
    head="$(git -C "$dir" rev-parse HEAD)"
    if [ "$head" != "$pinned" ]; then
        echo "check-components: $sibling is at $head, components.lock.json pins $name $pinned" >&2
        exit 1
    fi
    if [ -n "$(git -C "$dir" status --porcelain --untracked-files=no)" ]; then
        echo "check-components: $sibling has uncommitted changes; the build must match $pinned" >&2
        exit 1
    fi
    echo "check-components: $name at $pinned"
done
