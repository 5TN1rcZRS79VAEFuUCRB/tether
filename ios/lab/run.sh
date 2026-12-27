#!/bin/bash
# EXPERIMENT (branch list-try, never to be merged): runs the list's test app in a simulator, one way after the other.
#   ios/lab/run.sh iPad|iPhone "A B C …" SECONDS_EACH MINUTES [HOGS]
set -uo pipefail
kind=$1 ways=$2 seconds=$3 minutes=$4 hogs=${5:-0}
cd "$(dirname "$0")"
out=$PWD/out; rm -rf "$out" build; mkdir -p "$out" build/Lab.app
device=$(xcrun simctl list devices available -j | KIND=$kind python3 -c '
import json, os, sys
all = sorted(json.load(sys.stdin)["devices"].items())
print("there are", [r.split(".")[-1] for r, ds in all if ds], file=sys.stderr)
found = [d for r, ds in all if os.environ.get("IOS", "iOS") in r for d in ds if d["name"].startswith(os.environ["KIND"]) and (not os.environ.get("DEVICE") or d["name"] == os.environ["DEVICE"])]
print(found[-1]["name"], file=sys.stderr)
print(found[-1]["udid"])')
[ -n "$device" ] || exit 1
xcrun simctl shutdown all || true
xcrun simctl bootstatus "$device" -b > /dev/null &
booting=$!
python3 make.py || exit 1
cat > build/Lab.app/Info.plist <<'P'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>try.list.lab</string>
<key>CFBundleExecutable</key><string>Lab</string>
<key>CFBundleName</key><string>Lab</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>1.0</string>
<key>CFBundleVersion</key><string>1</string>
<key>MinimumOSVersion</key><string>18.0</string>
<key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
<key>UILaunchScreen</key><dict/>
<key>UIApplicationSceneManifest</key><dict><key>UIApplicationSupportsMultipleScenes</key><false/></dict>
<key>CADisableMinimumFrameDurationOnPhone</key><true/>
</dict></plist>
P
# As the tests build the app: Swift 5, nothing made faster.
xcrun --sdk iphonesimulator swiftc -parse-as-library -swift-version 5 -Onone -g -target arm64-apple-ios18.0-simulator \
    -module-name Lab -o build/Lab.app/Lab ./*.swift 2>&1 | grep -E "error|warning: var" | head -40
[ -x build/Lab.app/Lab ] || exit 1
# iOS goes by the SDK an app was built with: this one is to be taken for one of Xcode 26.
if [ -n "${AS:-}" ]; then
    vtool -set-build-version 7 18.0 "$AS" -replace -output build/Lab build/Lab.app/Lab && mv build/Lab build/Lab.app/Lab && chmod +x build/Lab.app/Lab
fi
vtool -show-build build/Lab.app/Lab | grep -E "platform|minos|sdk"
codesign -s - --force build/Lab.app
echo "$(date +%T) waiting for the simulator"
wait "$booting"
xcrun simctl install "$device" build/Lab.app || exit 1
for ((n = 0; n < hogs; n++)); do yes > /dev/null & done
echo "$(date +%T) starting on $(sysctl -n hw.ncpu) processors, $hogs of them taken"
# What it looks like, before anything counts.
for way in $(echo "$ways" | tr ' ' '\n' | sort -u | grep -E "^[AI]$"); do
    xcrun simctl io "$device" recordVideo --codec=h264 --force "$out/$kind-film-$way.mp4" > /dev/null 2>&1 &
    film=$!
    SIMCTL_CHILD_WAY=$way SIMCTL_CHILD_SECONDS=25 xcrun simctl launch --console "$device" try.list.lab 2>&1 | tr -d '\r' > "$out/$kind-film-$way.log" &
    sleep 9; xcrun simctl io "$device" screenshot "$out/$kind-film-$way.png" > /dev/null 2>&1
    wait $!
    kill -INT $film; wait $film
done
end=$((SECONDS + minutes * 60)) n=0
while [ $SECONDS -lt $end ]; do
    for way in $ways; do
        [ $SECONDS -lt $end ] || break
        n=$((n + 1)) sampled=0
        SIMCTL_CHILD_LOOK=1 SIMCTL_CHILD_WAY=$way SIMCTL_CHILD_SECONDS=$seconds \
            xcrun simctl launch --console "$device" try.list.lab 2>&1 | while IFS= read -r line; do
                echo "$line"
                case "$line" in
                *FROZEN*)
                    if [ ! -e "$out/$kind-frozen-$way$n.txt" ]; then
                        sudo -n sample Lab 2 -file "$out/$kind-frozen-$way$n.txt" > /dev/null 2>&1
                        xcrun simctl io "$device" screenshot "$out/$kind-frozen-$way$n.png" > /dev/null 2>&1 &
                    fi;;
                esac
            done | tee -a "$out/$kind.log" | grep -vE "starts on|^try.list.lab" | tr -d '\r' | cut -c1-1200
    done
done
kill $(jobs -p) 2> /dev/null
echo "--- in all"
for way in $(echo "$ways" | tr ' ' '\n' | sort -u); do
    echo "$way: started $(grep -c "^$way .*starts on" "$out/$kind.log"), done $(grep -c "^$way .*DONE" "$out/$kind.log"), frozen $(grep -c "^$way .*FROZEN" "$out/$kind.log"), free again $(grep -c "^$way .*FREE" "$out/$kind.log")"
done | tee "$out/$kind-sum.txt"
