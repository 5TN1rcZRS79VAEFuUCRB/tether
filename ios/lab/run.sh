#!/bin/bash
# EXPERIMENT (branch list-try, never to be merged): runs the list's test app in a simulator, one way after the other.
#   ios/lab/run.sh iPad|iPhone "A B C …" SECONDS_EACH MINUTES [HOGS]
set -uo pipefail
kind=$1 ways=$2 seconds=$3 minutes=$4 hogs=${5:-0}
cd "$(dirname "$0")"
out=$PWD/out; rm -rf "$out" build; mkdir -p "$out" build/Lab.app
device=$(xcrun simctl list devices available -j | KIND=$kind python3 -c '
import json, os, sys
found = [d for r, ds in sorted(json.load(sys.stdin)["devices"].items()) if "iOS" in r for d in ds if d["name"].startswith(os.environ["KIND"])]
print(found[-1]["udid"])')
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
    -module-name Lab -o build/Lab.app/Lab lab.swift pieces.swift 2>&1 | grep -E "error|warning: var" | head -40
[ -x build/Lab.app/Lab ] || exit 1
codesign -s - --force build/Lab.app
echo "$(date +%T) waiting for the simulator"
wait "$booting"
xcrun simctl install "$device" build/Lab.app || exit 1
for ((n = 0; n < hogs; n++)); do yes > /dev/null & done
echo "$(date +%T) starting on $(sysctl -n hw.ncpu) processors, $hogs of them taken"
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
                    if [ ! -e "$out/$kind-$way.txt" ]; then
                        sudo -n sample Lab 2 -file "$out/$kind-$way.txt" > /dev/null 2>&1
                        xcrun simctl io "$device" screenshot "$out/$kind-$way.png" > /dev/null 2>&1 &
                    fi;;
                esac
            done | tee -a "$out/$kind.log" | grep -vE "starts on|^try.list.lab" | tr -d '\r' | cut -c1-400
    done
done
kill $(jobs -p) 2> /dev/null
echo "--- in all"
for way in $(echo "$ways" | tr ' ' '\n' | sort -u); do
    echo "$way: started $(grep -c "^$way .*starts on" "$out/$kind.log"), done $(grep -c "^$way .*DONE" "$out/$kind.log"), frozen $(grep -c "^$way .*FROZEN" "$out/$kind.log"), free again $(grep -c "^$way .*FREE" "$out/$kind.log")"
done | tee "$out/$kind-sum.txt"
