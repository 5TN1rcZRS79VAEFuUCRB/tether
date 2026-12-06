#!/bin/sh
# Build Tether's core for iPhones and the simulator, with its Swift
# bindings. Needs a Mac with Xcode. Leaves:
#
#   ios/build/TetherCore.xcframework   the static library and its C header
#   ios/build/bindings/*.swift         compiled into the app
set -eu
cd "$(dirname "$0")/.."
export IPHONEOS_DEPLOYMENT_TARGET=17.0
out=ios/build
rm -rf "$out/TetherCore.xcframework" "$out/bindings" "$out/headers"
mkdir -p "$out/bindings" "$out/headers"

for target in aarch64-apple-ios aarch64-apple-ios-sim; do
    cargo rustc --locked --release -p tether-ffi --lib --crate-type staticlib --target "$target"
done

cargo run --locked -q -p tether-ffi --features bindgen --bin uniffi-bindgen -- \
    generate target/aarch64-apple-ios/release/libtether_ffi.a \
    --language swift --no-format --out-dir "$out/bindings"

mv "$out"/bindings/*.h "$out/headers/"
# Xcode only finds a module map under this name.
cat "$out"/bindings/*.modulemap > "$out/headers/module.modulemap"
rm "$out"/bindings/*.modulemap

xcodebuild -create-xcframework \
    -library target/aarch64-apple-ios/release/libtether_ffi.a -headers "$out/headers" \
    -library target/aarch64-apple-ios-sim/release/libtether_ffi.a -headers "$out/headers" \
    -output "$out/TetherCore.xcframework"
