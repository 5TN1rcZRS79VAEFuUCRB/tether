#!/bin/bash
# The tests on an iPhone and an iPad, on every iOS there are simulators for, side
# by side: for a Mac with room for that, which GitHub's don't have. Needs what
# ios/test.sh needs, and xcodegen.
#   ios/everywhere.sh                                         every test
#   ONLY=TetherTests ios/everywhere.sh "iPhone 27" "iPad 26"  just these, just there
# JOBS says how many run at once, else as many as fit into the memory. What went
# wrong, the pictures and the logs end up in ios/build/screenshots.
set -euo pipefail
cd "$(dirname "$0")/.."
out=ios/build/screenshots
long=TetherUITests/ChatTests/testSignUpChatAndComeBack

# One of them: a simulator and a server (by its port) that nobody else uses.
if [ "${1:-}" = --one ]; then
    IFS='|' read -r port kind ios part type runtime <<< "$2"
    name="$kind $ios $part" label=$kind-$ios-$part
    xcrun simctl list devices | grep -qF " $name (" || xcrun simctl create "$name" "$type" "$runtime" > /dev/null
    case $part in chat) export ONLY=$long;; rest) export SKIP=$long;; esac
    began=$(date +%s) said=passed
    for last in "" yes; do
        status=0
        PORT=$port NAME=$label IOS=$ios DEVICE=$name bash ios/test.sh "$kind" > "$out/$label.log" 2>&1 || status=$?
        # Held up by iOS, not by the app: once more, as new.
        if [ $status != 75 ] || [ -n "$last" ]; then break; fi
        echo "$label: iOS lost the end of an animation, so it starts again"
    done
    [ $status = 0 ] || said=FAILED
    xcrun xcresulttool export attachments --path "ios/build/$label.xcresult" --output-path "$out/$label" > /dev/null 2>&1 || true
    echo "$label: $said, $((($(date +%s) - began + 30) / 60)) minutes"
    grep '^failed:' "$out/$label.log" || true
    [ $said = passed ]; exit
fi

# Which there are. The long test runs beside the others, and starts last: a
# simulator that starts takes all the Mac has, and the others look closely at how
# things move.
rm -rf "$out"; mkdir -p "$out"
xcrun simctl list devices available -j | python3 -c '
import json, os, re, sys
places = {}
for runtime, devices in json.load(sys.stdin)["devices"].items():
    if "iOS-" not in runtime:
        continue
    version = [int(part) for part in runtime.split("iOS-")[1].split("-")]
    for place, device in enumerate(devices):
        # Rather a plain one than the largest or one that folds, and none of those made here.
        for kind, plain in ("iPhone", r"iPhone (\d+)$"), ("iPad", r"iPad \("):
            if device["name"].startswith(kind) and not re.search(r" (chat|rest|only)$", device["name"]):
                usual = re.match(plain, device["name"])
                number = int(usual[1]) if usual and usual.groups() else 0
                one = (version, bool(usual), number, place, device["deviceTypeIdentifier"], runtime)
                places[kind, version[0]] = max(places.get((kind, version[0]), one), one)
asked = sys.argv[1:] or ["%s %d" % place for place in sorted(places, key=lambda one: (-one[1], one[0]))]
port = 18195
for part in ["only"] if os.environ.get("ONLY") else ["rest", "chat"]:
    for place in asked:
        kind, ios = place.split()
        if (kind, int(ios)) not in places:
            sys.exit("no simulator for " + place)
        print(port, kind, ios, part, *places[kind, int(ios)][-2:], sep="|")
        port += 10
' "$@" > "$out/places.txt"

# Everything is built once. The core takes longest, and changes the least.
sum=$(find core ffi proto -type f | sort | xargs cat Cargo.lock Cargo.toml ios/core.sh | shasum -a 256)
if [ "$(cat ios/build/core.sum 2> /dev/null)" != "$sum" ]; then
    sh ios/core.sh
    echo "$sum" > ios/build/core.sum
fi
cargo build --locked -p tether-server -p tether-cli
xcodegen --quiet --spec ios/project.yml
rm -f ios/build/derived/Build/Products/*.xctestrun
xcodebuild build-for-testing -project ios/Tether.xcodeproj -scheme Tether -destination "generic/platform=iOS Simulator" \
    -derivedDataPath ios/build/derived CODE_SIGN_IDENTITY=- -quiet
BUILT=$(ls "$PWD"/ios/build/derived/Build/Products/*.xctestrun)
export BUILT

xargs -P "${JOBS:-$(($(sysctl -n hw.memsize) / 4000000000))}" -I '{}' bash ios/everywhere.sh --one '{}' < "$out/places.txt"
