#!/usr/bin/env bash
# macOS only. Launches the packaged app, quits it one of six ways and checks that nothing it
# started is left behind: no thingblock-link, arduino-cli, discovery tools, nothing on port 3030.
# Then the next launch must show a window again (a leftover helper makes macOS think the app is
# still running, and "open" then shows nothing).
#
#   scripts/check-quit-clean.sh /path/to/ThingEdu.app [rounds] [modes]
#
# modes: space separated, from cmdq menu button dock term appleevent (default: all six).
# appleevent = `tell application id "<bundle id>" to quit`, the request log out and shut down send.
# Every launch also checks that LaunchServices lists exactly one app with the bundle id: the helper
# must not register as a second one (no second Dock icon, and an Apple event addressed by id
# would reach the helper instead of the app).
# LAUNCH=exec starts the executable directly instead of through "open" (use it when the app sits
# on an external drive: "open" makes the app itself the one macOS asks "access files on a
# removable volume?", and the helper then waits on that question).
# It opens the real app window for a few seconds per round: do not run it while someone is
# working on this computer's screen. Needs Accessibility permission for System Events.
set -uo pipefail

APP="${1:?usage: check-quit-clean.sh /path/to/ThingEdu.app [rounds] [modes]}"
ROUNDS="${2:-5}"
MODES="${3:-cmdq menu button dock term appleevent}"
# NAME is what people see (the bundle name: Dock item, "Quit <name>" menu entry); PROC is the
# executable and process name, which can differ (ThingEdu.app runs a binary called ThingBlock).
NAME="$(basename "$APP" .app)"
PROC="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$APP/Contents/Info.plist")"
EXE="$APP/Contents/MacOS"
BUNDLE_ID="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$APP/Contents/Info.plist")"

leftovers() {
    pgrep -fl "$EXE|thingblock-link|arduino-cli|serial-discovery|mdns-discovery" | grep -v "pgrep\|check-quit-clean"
    lsof -nP -iTCP:3030 -sTCP:LISTEN 2>/dev/null | tail -n +2
}

app_pid() { pgrep -f "$EXE/$PROC\$" | head -1; }

wait_for() { # <seconds> <command...>
    local n=$1
    shift
    for _ in $(seq "$n"); do
        "$@" && return 0
        sleep 1
    done
    return 1
}

# The helper runs from the app bundle's binary folder; registered as an app (of any kind) under the
# app's bundle id, it would be what `tell application id` talks to. Only the app itself may be.
apps_with_bundle_id() { lsappinfo list | grep -c "bundleID=\"$BUNDLE_ID\""; }
link_up() { lsof -nP -iTCP:3030 -sTCP:LISTEN >/dev/null 2>&1; }
all_gone() { [ -z "$(leftovers)" ]; }
windows() {
    osascript -e "tell application \"System Events\" to tell process \"$PROC\" to count windows" 2>/dev/null
}

failures=0
for mode in $MODES; do
    for round in $(seq "$ROUNDS"); do
        if ! all_gone; then
            echo "FAIL $mode #$round: leftovers before launch"
            leftovers
            failures=$((failures + 1))
            continue
        fi
        if [ "${LAUNCH:-open}" = exec ]; then
            (cd / && nohup "$EXE/$PROC" >/dev/null 2>&1 &)
        else
            open -n "$APP"
        fi
        if ! wait_for 60 link_up; then
            echo "FAIL $mode #$round: link never listened on 3030"
            failures=$((failures + 1))
        fi
        if ! wait_for 15 test "$(windows)" -ge 1; then
            echo "FAIL $mode #$round: no window after launch"
            failures=$((failures + 1))
        fi
        sleep 2 # the helper registers a moment after it listens
        count="$(apps_with_bundle_id)"
        if [ "$count" != 1 ]; then
            echo "FAIL $mode #$round: $count apps registered as $BUNDLE_ID (want 1: the helper must not be one)"
            failures=$((failures + 1))
        fi
        pid="$(app_pid)"
        case "$mode" in
            cmdq)
                osascript -e "tell application \"System Events\" to tell process \"$PROC\" to set frontmost to true" \
                    -e 'delay 0.5' \
                    -e 'tell application "System Events" to keystroke "q" using command down' ;;
            menu)
                osascript -e "tell application \"System Events\" to tell process \"$PROC\" to click menu item \"Quit $NAME\" of menu 1 of menu bar item 2 of menu bar 1" >/dev/null ;;
            button)
                osascript -e "tell application \"System Events\" to tell process \"$PROC\" to click (first button of window 1 whose subrole is \"AXCloseButton\")" >/dev/null ;;
            dock)
                osascript -e 'tell application "System Events" to tell process "Dock" to set theItem to UI element "'"$NAME"'" of list 1' \
                    -e 'tell application "System Events" to tell process "Dock" to perform action "AXShowMenu" of (UI element "'"$NAME"'" of list 1)' \
                    -e 'delay 0.6' \
                    -e 'tell application "System Events" to tell process "Dock" to click menu item "Quit" of menu 1 of (UI element "'"$NAME"'" of list 1)' >/dev/null ;;
            appleevent) osascript -e "tell application id \"$BUNDLE_ID\" to quit" ;;
            term) kill -TERM "$pid" ;;
        esac
        if wait_for 12 all_gone; then
            echo "PASS $mode #$round"
        else
            echo "FAIL $mode #$round: still running 12 s after quit:"
            leftovers
            failures=$((failures + 1))
            pkill -f "$EXE"
            pkill -f arduino-cli
            sleep 1
        fi
    done
done

echo "failures: $failures"
exit $((failures > 0))
