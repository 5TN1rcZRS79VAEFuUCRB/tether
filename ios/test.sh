#!/bin/bash
# Run the app's tests in a simulator against a throwaway local server, with
# tether-cli as Bob, the other person. Needs ios/core.sh first, and tests calls
# if there's a livekit-server.
#   ios/test.sh [iPhone|iPad]
#   ONLY=TetherUITests/ChatTests/testQuickly ios/test.sh
#   IOS=26 DEVICE="iPhone 17" ios/test.sh     (else the newest)
# ios/everywhere.sh runs several of it at once: each with a PORT, a NAME and a
# simulator of its own, all with the tests it has BUILT.
set -euo pipefail
kind=${1:-iPhone} label=${NAME:-${1:-iPhone}} port=${PORT:-18095}
cd "$(dirname "$0")/.."
work=$(mktemp -d)
pids=()
trap 'kill "${pids[@]}" 2>/dev/null || true; echo "--- bob"; cat "$work/bob.log" || true; echo "--- erin"; tail -20 "$work/erin.log" || true; [ -z "${BUILT:-}" ] || xcrun simctl shutdown "${device:-}" || true; mkdir -p ios/build/screenshots; for log in server private livekit tests; do cp "$work/$log.log" "ios/build/screenshots/$label-$log.log" || true; done; rm -rf "$work"' EXIT

device=$(xcrun simctl list devices available -j | KIND=$kind python3 -c '
import json, os, sys
version = lambda runtime: [int(part) for part in runtime.split("iOS-")[1].split("-")]
all = [(version(r), d) for r, ds in json.load(sys.stdin)["devices"].items() if "iOS-" in r for d in ds]
found = [(v, d) for v, d in sorted(all, key=lambda one: one[0]) if d["name"].startswith(os.environ["KIND"])
         and str(v[0]) == (os.environ.get("IOS") or str(v[0])) and d["name"] == (os.environ.get("DEVICE") or d["name"])]
print(*found[-1][0], found[-1][1]["name"], file=sys.stderr)
print(found[-1][1]["udid"])')
if [ -n "${BUILT:-}" ]; then
    # As new: nobody is signed in from the last time.
    xcrun simctl shutdown "$device" 2> /dev/null || true
    xcrun simctl erase "$device"
else
    xcrun simctl shutdown all || true
fi
# Starting takes minutes, so everything is built meanwhile.
xcrun simctl bootstatus "$device" -b > /dev/null &
booting=$!

# What's built already stays as it is: the tests beside this one use it, and on a Mac cargo takes it away for a moment.
[ -n "${BUILT:-}" ] || cargo build --locked -p tether-server -p tether-cli
cat > "$work/tether.toml" <<TOML
listen = "127.0.0.1:$port"
data_dir = "$work/server"
[signup]
per_ip_per_day = 100
TOML
target/debug/tether-server --config "$work/tether.toml" serve > "$work/server.log" 2>&1 &
pids+=($!)
# Somebody's own, that only lets people in who have a code.
cat > "$work/private.toml" <<TOML
listen = "127.0.0.1:$((port + 1))"
data_dir = "$work/private"
[signup]
invite_only = true
TOML
invited=$(target/debug/tether-server --config "$work/private.toml" admin invite)
export TEST_RUNNER_TETHER_PRIVATE="http://127.0.0.1:$((port + 1)) $invited"
target/debug/tether-server --config "$work/private.toml" serve > "$work/private.log" 2>&1 &
pids+=($!)

# For the calls between two pretend people (ios/Tests/CallTests.swift).
if command -v livekit-server > /dev/null; then
    calls=$((port - 10215))
    livekit-server --dev --config-body "port: $calls
rtc: {tcp_port: $((calls + 1)), udp_port: $((calls + 2)), use_external_ip: false}" > "$work/livekit.log" 2>&1 &
    pids+=($!)
    export TEST_RUNNER_TETHER_TEST_LIVEKIT=ws://127.0.0.1:$calls
fi

export TETHER_SERVER=http://127.0.0.1:$port TETHER_DATA="$work/bob"
export TEST_RUNNER_TETHER_SERVER=$TETHER_SERVER
cli=target/debug/tether-cli
for _ in $(seq 30); do "$cli" register bob && break; sleep 1; done

# An answer for alice in the group she makes. Then another device of hers:
# the iPhone links it, and removes it or is removed by it.
laptop() {
    until "$cli" accept "Lake trip" 2> /dev/null; do sleep 1; done
    until "$cli" read "Lake trip" | grep -q "are you coming"; do sleep 1; done
    # Not before she has closed the app: read at once, it would leave no mark in her list.
    sleep 10
    "$cli" send "Lake trip" "@alice sure"
    until "$cli" read alice | grep -q "link my laptop"; do sleep 1; done
    TETHER_DATA="$work/laptop" "$cli" link --device Laptop > "$work/link.txt" 2>&1 &
    linking=$!
    until code=$(grep -oE '[0-9]{4}-[0-9]{4}-[0-9]{4}' "$work/link.txt" | head -1) && [ -n "$code" ]; do sleep 1; done
    "$cli" send alice "the code is $code"
    wait "$linking"
    until TETHER_DATA="$work/laptop" "$cli" read bob | grep -q "take this phone off"; do
        # Removed itself.
        TETHER_DATA="$work/laptop" "$cli" devices > "$work/devices.txt" || return 0
        sleep 1
    done
    TETHER_DATA="$work/laptop" "$cli" remove-device "$(awk '$2 == "ios" { print $1 }' "$work/devices.txt")"
}

bob() {
    tries=0
    until "$cli" accept alice; do
        sleep 2
        tries=$((tries + 1))
        # The app says it sent something by now: where did it get to?
        if [ $((tries % 30)) = 0 ]; then
            echo "still nothing from alice; bob has:"
            "$cli" list || true
            sqlite3 -readonly "$work/server/tether.db" "SELECT 'group', g.group_id, g.epoch, d.device_id, u.username
                FROM groups g LEFT JOIN group_members m USING (group_id) LEFT JOIN devices d USING (device_id)
                LEFT JOIN users u USING (user_id);
                SELECT 'keys', device_id, last_resort, COUNT(*) FROM key_packages GROUP BY 2, 3;
                SELECT 'inbox', device_id, kind, COUNT(*) FROM inbox GROUP BY 2, 3" || true
        fi
    done
    until "$cli" read alice | grep -q "hello from the iPhone"; do sleep 1; done
    id=$("$cli" read alice | awk '/hello from the iPhone/ { print $2; exit }')
    "$cli" send alice hi from bob
    "$cli" reply alice "$id" answering you
    "$cli" react alice "$id" 👍
    "$cli" send-file alice ios/Tether/Assets.xcassets/AppIcon.appiconset/icon.png --caption "a picture"
    "$cli" send-file alice ios/Tests/clip.mp4
    "$cli" send alice see https://example.com
    "$cli" voice alice ios/Tests/tone.ogg --ms 3000
    # Something to scroll through: pictures of all shapes between short and long texts.
    until "$cli" read alice | grep -q "send pictures"; do
        # The quick test has none, and goes on with the group.
        if "$cli" list | grep -q "Lake trip"; then laptop; return; fi
        sleep 1
    done
    icon=ios/Tether/Assets.xcassets/AppIcon.appiconset/icon.png
    shapes=("300 900" "900 300" "600 600" "80 700" "1000 420")
    for n in $(seq 1 30); do
        read -r height width <<< "${shapes[$((n % 5))]}"
        sips -z "$height" "$width" "$icon" --out "$work/$n.png" > /dev/null
        "$cli" send-file alice "$work/$n.png"
        "$cli" send alice "line $n"
        if [ $((n % 4)) = 0 ]; then "$cli" send alice "$(printf 'a long message that takes up several lines %.0s' $(seq 9))"; fi
    done
    "$cli" send alice end of the pictures
    # Photos picked several at a time arrive upright, with nothing left to turn.
    until [ "$("$cli" read alice | grep -c 'file Photo.jpg')" -ge 2 ]; do sleep 1; done
    sleep 10
    verdict="photos upright" found=0
    for id in $("$cli" read alice | grep -o 'file Photo.jpg ([^)]*) id [0-9a-f]*' | awk '{ print $NF }'); do
        "$cli" get-file alice "$id" "$work/got.jpg"
        size=$(sips -g pixelWidth -g pixelHeight -g orientation "$work/got.jpg" | awk '/pixel|orientation/ { sub(":", "", $1); printf "%s=%s ", $1, $2 }')
        echo "received $size"
        case "$size" in *orientation=[2-8]*) verdict="photos turned: $size";; esac
        case "$size" in "pixelWidth=400 pixelHeight=300 "*) verdict="photos sideways: $size";; esac
        case "$size" in "pixelWidth=300 pixelHeight=400 "*) found=1;; esac
    done
    if [ "$verdict" = "photos upright" ] && [ "$found" = 0 ]; then verdict="the sideways photo didn't come"; fi
    "$cli" send alice "$verdict"
    # A message taller than the screen, last in the chat, sent while the
    # iPhone has left the app with the chat open.
    until "$cli" read alice | grep -q "back in a minute"; do sleep 1; done
    sleep 20
    "$cli" send alice "A very long message. $(printf 'It goes on and on, line after line, more than a screen of it. %.0s' $(seq 40))the very end"
    # Two voice messages play one after the other, and the long one keeps
    # playing while new messages push it away.
    until "$cli" read alice | grep -q "play it"; do sleep 1; done
    "$cli" voice alice ios/Tests/tone.ogg --ms 3000
    "$cli" voice alice ios/Tests/long.ogg --ms 60000
    until "$cli" read alice | grep -q "it's playing"; do sleep 1; done
    for n in $(seq 1 25); do "$cli" send alice "after the voice $n"; done
    # More than a chat loads at once: scrolling up brings the older ones.
    until "$cli" read alice | grep -q "send lots"; do sleep 1; done
    for n in $(seq 1 260); do "$cli" send alice "filler $n"; done
    "$cli" send alice "end of the filler"
    until "$cli" read alice | grep -q "send a gif"; do sleep 1; done
    "$cli" send-file alice ios/Tests/moving.gif
    # Sent while the app isn't running: more than fits on a screen, then a few.
    until "$cli" read alice | grep -q "leaving for a bit"; do sleep 1; done
    sleep 5
    for n in $(seq 1 60); do "$cli" send alice "missed $n"; done
    until "$cli" read alice | grep -q "leaving again"; do sleep 1; done
    sleep 5
    for n in 61 62; do "$cli" send alice "missed $n"; done
    laptop
}
bob > "$work/bob.log" 2>&1 &
pids+=($!)

# Somebody who talks a lot, with whoever writes to her (ChatTests.testWhereItOpens).
erin() {
    export TETHER_DATA="$work/erin"
    "$cli" register erin
    until you=$(for name in dana alice carol; do "$cli" accept "$name" > /dev/null 2>&1 && echo "$name" && break; done) && [ -n "$you" ]; do sleep 2; done
    until "$cli" read "$you" | grep -q "talk to me"; do sleep 1; done
    words=(ok "see you there" "I'll bring the tent and the big lamp, can you take the stove and something to eat for the first evening?"
        "no" "that one was fun" "wait, is it this Saturday or the one after? I have to work until six on the first" "haha")
    for n in $(seq 1 150); do "$cli" send "$you" "${words[$((n * n % 7))]}"; done
    "$cli" send "$you" "that's all for now"
    answered=0 said=0
    while sleep 1; do
        "$cli" read --limit 1000 "$you" | grep -oE '[0-9]+ more$' | tail -n +$((answered + 1)) > "$work/asked.txt" || true
        while read -r n _; do
            for _ in $(seq "$n"); do said=$((said + 1)); "$cli" send "$you" "answer $said" < /dev/null; done
            answered=$((answered + 1))
        done < "$work/asked.txt"
    done
}
erin > "$work/erin.log" 2>&1 &
pids+=($!)

if [ -n "${BUILT:-}" ]; then
    test=(-xctestrun "$BUILT" -destination "id=$device" -derivedDataPath "$work/derived")
else
    test=(-project ios/Tether.xcodeproj -scheme Tether -destination "id=$device"
        -derivedDataPath ios/build/derived CODE_SIGN_IDENTITY=-)
    echo "$(date +%T) building the app"
    build() { xcodebuild build-for-testing "${test[@]}" -quiet 2>&1 | tee "$work/build.log"; }
    # On a fresh Mac, Xcode may not know the simulator before it has started.
    build || { grep -q "Unable to find a device" "$work/build.log"; xcrun simctl bootstatus "$device" > /dev/null; sleep 10; build; }
fi
# Fully started before the tests: on a busy machine the app wouldn't open.
echo "$(date +%T) waiting for the simulator"
wait "$booting"
# Its push service wants a certificate from the Mac. Where it gets none, as in an account nobody is signed in to, it
# asks again at once, for ever. Nothing here needs it.
xcrun simctl spawn "$device" launchctl bootout user/foreground/com.apple.apsd 2> /dev/null || true
# After its first start it goes on tidying up for a minute or so, with all the Mac has. Whatever looks closely at how
# something moves would see it stutter.
settle() {
    local busy calm=0
    for _ in $(seq 60); do
        busy=$(ps -Ao pid=,ppid=,%cpu=,command= | awk -v id="$device" '
            index($0, "launchd_sim") && index($0, id) { all = $1 }
            { parent[NR] = $2; takes[NR] = $3 }
            END { for (one in parent) if (parent[one] == all) sum += takes[one]; print int(sum) }')
        if [ "$busy" -lt 50 ]; then calm=$((calm + 1)); else calm=0; fi
        [ "$calm" -lt 2 ] || return 0
        sleep 3
    done
}
settle
echo "$(date +%T) testing"
# Calls turn the microphone back on after Deafen; without the permission the
# app (rightly) refuses and says to allow it in Settings.
xcrun simctl privacy "$device" grant microphone xyz.t3500000.tether
# A photo saved sideways, as iPhones save them: 400 by 300, noted as turned
# a quarter, so 300 by 400 the right way up.
sips -s format jpeg -z 300 400 ios/Tether/Assets.xcassets/AppIcon.appiconset/icon.png --out "$work/flat.jpg" > /dev/null
python3 - "$work/flat.jpg" "$work/sideways.jpg" <<'PY'
import sys
data = open(sys.argv[1], "rb").read()
tiff = b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0"
exif = b"Exif\0\0" + tiff
open(sys.argv[2], "wb").write(data[:2] + b"\xff\xe1" + (len(exif) + 2).to_bytes(2, "big") + exif + data[2:])
PY
xcrun simctl addmedia "$device" "$work/sideways.jpg"
mkdir -p ios/build/screenshots
rm -rf "ios/build/$label.xcresult" "ios/build/screenshots/$label-failed-"*.txt

# keep NAME SECONDS writes what the app is doing right now next to the screenshots.
keep() {
    local app
    app=$(pgrep -f "$device/.*/Tether.app/Tether" | head -1) || return 0
    # One that has only just started belongs to the next test.
    case $(ps -o etime= -p "$app" | tr -d ' ') in 00:0[01]) return 0;; esac
    sudo -n sample "$app" "$2" -mayDie -file "ios/build/screenshots/$label-$1.txt" ||
        sample "$app" "$2" -mayDie -file "ios/build/screenshots/$label-$1.txt" || true
}

# It does when the app freezes.
frozen() {
    busy=0
    while sleep 5; do
        pid=$(pgrep -f "$device/.*/Tether.app/Tether" | head -1) || { busy=0; continue; }
        cpu=$(ps -o %cpu= -p "$pid" | cut -d. -f1 | tr -d ' ') || true
        if [ "${cpu:-0}" -ge 80 ]; then busy=$((busy + 1)); else busy=0; fi
        if [ "$busy" = 4 ]; then keep frozen 2; fi
    done
}
frozen > /dev/null 2>&1 &
pids+=($!)

# And when a test fails, at once: the next one starts the app anew.
failed() {
    local line name last= sampling=
    while IFS= read -r line; do
        case $line in *": error: "* | "Test "[Cc]"ase "*" failed "*) echo "$line";; *) continue;; esac
        [[ ${line#*: error: } =~ test[A-Z][A-Za-z0-9_]* ]] || continue
        name=${BASH_REMATCH[0]}
        if [ "$name" = "$last" ] || { [ -n "$sampling" ] && kill -0 "$sampling" 2> /dev/null; }; then continue; fi
        keep "failed-$name" 1 < /dev/null > /dev/null 2>&1 &
        sampling=$! last=$name
    done
    # The last sample may take a little longer than the tests.
    for _ in $(seq 10); do
        [ -n "$sampling" ] && kill -0 "$sampling" 2> /dev/null || break
        sleep 1
    done
}

# Now and then iOS 27 never says that one of its own animations is over when the display turns. The app goes on as if
# nothing was, but the tests wait a minute for that before everything they press, and fail. Exit code 75 says so.
held() {
    until [ "$(grep -c "App animations complete notification not received" "$work/tests.log" 2> /dev/null)" -ge 3 ]; do sleep 5; done
    touch "$work/held"
    pkill -f "xcodebuild test-without-building .*/$label.xcresult"
}
held > /dev/null 2>&1 &
pids+=($!)

# Everything, unless told which (then as many as named).
which=(-skip-testing:TetherUITests/StoreScreenshots -skip-testing:TetherUITests/ChatTests/testQuickly)
for name in ${SKIP:-}; do which+=("-skip-testing:$name"); done
if [ -n "${ONLY:-}" ]; then which=(); for name in $ONLY; do which+=("-only-testing:$name"); done; fi
# With -quiet it wouldn't say that a test has failed until all are through.
NSUnbufferedIO=YES xcodebuild test-without-building "${test[@]}" -resultBundlePath "ios/build/$label.xcresult" \
    "${which[@]}" -parallel-testing-enabled NO 2>&1 | tee "$work/tests.log" | failed || {
    status=$?
    [ ! -e "$work/held" ] || { echo "iOS lost the end of an animation"; exit 75; }
    tail -n 30 "$work/tests.log"
    xcrun xcresulttool get test-results summary --path "ios/build/$label.xcresult" | python3 -c '
import json, sys
for failure in json.load(sys.stdin).get("testFailures", []):
    print("failed:", failure.get("testName"), "-", failure.get("failureText"))' || true
    exit $status
}
