#!/bin/bash
# Run the app's tests in a simulator against a throwaway local server, with
# tether-cli as Bob, the other person. Needs ios/core.sh first.
set -euo pipefail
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
    "$cli" voice alice ios/Tests/tone.ogg --ms 3000
}
bob > "$work/bob.log" 2>&1 &
pids+=($!)

device=$(xcrun simctl list devices available -j | python3 -c '
import json, sys
phones = [d for r, ds in sorted(json.load(sys.stdin)["devices"].items()) if "iOS" in r for d in ds if d["name"].startswith("iPhone")]
print(phones[-1]["udid"])')
rm -rf ios/build/tests.xcresult
xcodebuild test -project ios/Tether.xcodeproj -scheme Tether -destination "id=$device" \
    -derivedDataPath ios/build/derived -resultBundlePath ios/build/tests.xcresult \
    -parallel-testing-enabled NO CODE_SIGN_IDENTITY=- -quiet
