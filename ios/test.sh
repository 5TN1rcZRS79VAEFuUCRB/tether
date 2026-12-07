#!/bin/bash
# Run the app's tests in a simulator against a throwaway local server, with
# tether-cli as Bob, the other person. Needs ios/core.sh first.
#   ios/test.sh [iPhone|iPad]
set -euo pipefail
kind=${1:-iPhone}
cd "$(dirname "$0")/.."
work=$(mktemp -d)
pids=()
trap 'kill "${pids[@]}" 2>/dev/null || true; echo "--- bob"; cat "$work/bob.log" || true; rm -rf "$work"' EXIT

cargo build --locked -p tether-server -p tether-cli
cat > "$work/tether.toml" <<TOML
listen = "127.0.0.1:18095"
data_dir = "$work/server"
[signup]
per_ip_per_day = 100
TOML
target/debug/tether-server --config "$work/tether.toml" serve > "$work/server.log" 2>&1 &
pids+=($!)

export TETHER_SERVER=http://127.0.0.1:18095 TETHER_DATA="$work/bob"
cli=target/debug/tether-cli
for _ in $(seq 30); do "$cli" register bob && break; sleep 1; done

bob() {
    until "$cli" accept alice; do sleep 2; done
    until "$cli" read alice | grep -q "hello from the iPhone"; do sleep 1; done
    id=$("$cli" read alice | awk '/hello from the iPhone/ { print $2; exit }')
    "$cli" send alice hi from bob
    "$cli" reply alice "$id" answering you
    "$cli" react alice "$id" 👍
    "$cli" send-file alice ios/Tether/Assets.xcassets/AppIcon.appiconset/icon.png --caption "a picture"
    "$cli" send-file alice ios/Tests/clip.mp4
    "$cli" send alice see https://example.com
    "$cli" voice alice ios/Tests/tone.ogg --ms 3000
}
bob > "$work/bob.log" 2>&1 &
pids+=($!)

device=$(xcrun simctl list devices available -j | KIND=$kind python3 -c '
import json, os, sys
found = [d for r, ds in sorted(json.load(sys.stdin)["devices"].items()) if "iOS" in r for d in ds if d["name"].startswith(os.environ["KIND"])]
print(found[-1]["udid"])')
# One at a time, and fully started: on a busy machine the app wouldn't open.
xcrun simctl shutdown all || true
xcrun simctl bootstatus "$device" -b > /dev/null
rm -rf "ios/build/$kind.xcresult"

# If the app freezes, keep what it was doing next to the screenshots.
frozen() {
    mkdir -p ios/build/screenshots
    busy=0
    while sleep 5; do
        pid=$(pgrep -x Tether | head -1) || { busy=0; continue; }
        cpu=$(ps -o %cpu= -p "$pid" | cut -d. -f1 | tr -d ' ') || true
        if [ "${cpu:-0}" -ge 80 ]; then busy=$((busy + 1)); else busy=0; fi
        if [ "$busy" = 4 ]; then sudo -n sample "$pid" 2 -file "ios/build/screenshots/$kind-frozen.txt" || true; fi
    done
}
frozen > /dev/null 2>&1 &
pids+=($!)
xcodebuild test -project ios/Tether.xcodeproj -scheme Tether -destination "id=$device" \
    -derivedDataPath ios/build/derived -resultBundlePath "ios/build/$kind.xcresult" \
    -parallel-testing-enabled NO CODE_SIGN_IDENTITY=- -quiet
