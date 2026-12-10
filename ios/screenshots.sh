#!/bin/bash
# The App Store's screenshots: the app in a simulator against a throwaway
# server, with tether-cli playing three friends. Needs ios/core.sh first.
#   ios/screenshots.sh [iPhone|iPad]
# They end up in ios/build/store/<kind>.
set -euo pipefail
kind=${1:-iPhone}
cd "$(dirname "$0")/.."
work=$(mktemp -d)
pids=()
trap 'kill "${pids[@]}" 2>/dev/null || true; echo "--- friends"; cat "$work/friends.log" || true; rm -rf "$work"' EXIT

cargo build --locked -p tether-server -p tether-cli
cat > "$work/tether.toml" <<TOML
listen = "127.0.0.1:18095"
data_dir = "$work/server"
[signup]
per_ip_per_day = 100
TOML
target/debug/tether-server --config "$work/tether.toml" serve > "$work/server.log" 2>&1 &
pids+=($!)

export TETHER_SERVER=http://127.0.0.1:18095
cli=target/debug/tether-cli
maya() { TETHER_DATA="$work/maya" "$cli" "$@"; }
leo() { TETHER_DATA="$work/leo" "$cli" "$@"; }
sam() { TETHER_DATA="$work/sam" "$cli" "$@"; }
for _ in $(seq 30); do maya register maya && break; sleep 1; done
leo register leo
sam register sam

id_of() { # who, conversation, text
    "$1" read "$2" | awk -v text="$3" 'index($0, text) { print $2; exit }'
}

friends() {
    # Jordan is whoever signs up in the app.
    until leo group "Weekend trip" jordan maya; do sleep 2; done
    maya accept "Weekend trip"
    leo send "Weekend trip" "Cabin's booked for Saturday 🎉"
    maya send-file "Weekend trip" ios/Tests/store/lake.jpg --caption "The view from the deck 😍"
    leo send "Weekend trip" "Who's bringing the speaker?"
    sam dm jordan
    sam send jordan "Sent you the playlist for the drive 🎶"
    maya dm jordan
    maya send jordan "Are we still on for coffee tomorrow?"
    maya voice jordan ios/Tests/tone.ogg --ms 14000
    until maya read "Weekend trip" | grep -q "the speaker and snacks"; do sleep 1; done
    maya react "Weekend trip" "$(id_of maya "Weekend trip" "the speaker and snacks")" ❤️
    leo send "Weekend trip" "Legend 🙌"
    until maya read jordan | grep -q "the usual place"; do sleep 1; done
    maya react jordan "$(id_of maya jordan "the usual place")" 👍
    maya reply jordan "$(id_of maya jordan "the usual place")" "Perfect, see you there ☕"
    until maya read jordan | grep -q "on my way"; do sleep 1; done
    sam send jordan "Did it work?"
}
friends > "$work/friends.log" 2>&1 &
pids+=($!)

device=$(xcrun simctl list devices available -j | KIND=$kind python3 -c '
import json, os, sys
want = {"iPhone": ["Pro Max", "Plus", ""], "iPad": ["iPad Pro 13", "iPad Pro (12.9", "iPad Air 13", ""]}[os.environ["KIND"]]
found = [d for r, ds in sorted(json.load(sys.stdin)["devices"].items()) if "iOS" in r for d in ds if d["name"].startswith(os.environ["KIND"])]
for part in want:
    match = [d for d in found if part in d["name"]]
    if match:
        print(match[-1]["udid"]); break')
xcrun simctl shutdown all || true
xcrun simctl bootstatus "$device" -b > /dev/null
xcrun simctl ui "$device" appearance dark
xcrun simctl status_bar "$device" override --time 9:41 --dataNetwork wifi --wifiMode active --wifiBars 3 \
    --cellularMode active --cellularBars 4 --batteryState charged --batteryLevel 100
rm -rf "ios/build/store-$kind.xcresult"
xcodebuild test -project ios/Tether.xcodeproj -scheme Tether -destination "id=$device" \
    -derivedDataPath ios/build/derived -resultBundlePath "ios/build/store-$kind.xcresult" \
    -only-testing:TetherUITests/StoreScreenshots -parallel-testing-enabled NO CODE_SIGN_IDENTITY=- -quiet || status=$?
# Kept either way: on a failure they show where it stopped.
mkdir -p "ios/build/store/$kind"
xcrun xcresulttool export attachments --path "ios/build/store-$kind.xcresult" --output-path "ios/build/store/$kind" || true
exit "${status:-0}"
