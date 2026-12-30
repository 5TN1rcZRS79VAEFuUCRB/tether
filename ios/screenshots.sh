#!/bin/bash
# The App Store's screenshots: the app in a simulator, linked to the account of
# a made-up person whose friends have been writing for a week (design/people).
# Needs ios/core.sh first. With LOOK=1, also all kinds of calls.
#   ios/screenshots.sh [iPhone|iPad]
# They end up in ios/build/store/<kind>.
set -euo pipefail
kind=${1:-iPhone}
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'kill "$(cat "$work/server.pid")" "${friend:-}" 2>/dev/null || true; rm -rf "$work"' EXIT

cargo build --locked -p tether-server -p tether-cli
device=$(xcrun simctl list devices available -j | KIND=$kind python3 -c '
import json, os, sys
want = {"iPhone": ["Pro Max", "Plus", ""], "iPad": ["iPad Pro 13", "iPad Pro (12.9", "iPad Air 13", ""]}[os.environ["KIND"]]
found = [d for r, ds in sorted(json.load(sys.stdin)["devices"].items()) if "iOS" in r for d in ds if d["name"].startswith(os.environ["KIND"])]
for part in want:
    match = [d for d in found if part in d["name"]]
    if match:
        print(match[-1]["udid"]); break')
xcrun simctl shutdown all || true
# It may still be signed in from the last time.
xcrun simctl erase "$device"
xcrun simctl bootstatus "$device" -b > /dev/null
if [ "$kind" = iPad ]; then
    # Settings > Multitasking & Gestures > Full Screen Apps. With windows every
    # picture has a mark in its corner, for pulling the window smaller.
    for windows in SBChamoisWindowingEnabled SBMedusaMultitaskingEnabled; do
        xcrun simctl spawn "$device" defaults write com.apple.springboard "$windows" -bool false
    done
    xcrun simctl shutdown "$device"
    xcrun simctl bootstatus "$device" -b > /dev/null
fi
xcrun simctl ui "$device" appearance dark
# Not "charged": that battery is green, with a flash on it.
xcrun simctl status_bar "$device" override --time 9:41 --dataNetwork wifi --wifiMode active --wifiBars 3 \
    --cellularMode active --cellularBars 4 --batteryState discharging --batteryLevel 100
test=(-project ios/Tether.xcodeproj -scheme Tether -destination "id=$device" -derivedDataPath ios/build/derived)
xcodebuild build-for-testing "${test[@]}" CODE_SIGN_IDENTITY=- -quiet

# Only now, for what was written last to be a few minutes old.
design/people/week.py "$work" 18095
approve() {
    until [ -s "$work/code" ]; do sleep 1; done
    robin=(target/debug/tether-cli --data "$work/robin")
    "${robin[@]}" approve "$(cat "$work/code")"
    # Lets the new device into the chats.
    for _ in 1 2 3; do sleep 2; "${robin[@]}" list > /dev/null; done
}
approve &
friend=$!
export TEST_RUNNER_TETHER_CODE=$work/code TEST_RUNNER_TETHER_CAMERAS=$PWD/design/people/cameras TEST_RUNNER_TETHER_LOOK=${LOOK:-}
rm -rf "ios/build/store-$kind.xcresult"
xcodebuild test-without-building "${test[@]}" -resultBundlePath "ios/build/store-$kind.xcresult" \
    -only-testing:TetherUITests/StoreScreenshots -parallel-testing-enabled NO -quiet || status=$?
# Kept either way: on a failure they show where it stopped.
mkdir -p "ios/build/store/$kind"
xcrun xcresulttool export attachments --path "ios/build/store-$kind.xcresult" --output-path "ios/build/store/$kind" || true
exit "${status:-0}"
