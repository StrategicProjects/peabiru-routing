#!/bin/bash
# Build the Swift package: the library for iOS (devices and the simulator of
# Macs with Apple silicon) and for macOS, the Swift code that calls it, and
# PeabiruFFI.xcframework, into swift/. Then `swift/` is a package like any
# other: `swift test`, or a local package of an Xcode project.
#
# Needs Rust with the targets aarch64-apple-ios, aarch64-apple-ios-sim and
# aarch64-apple-darwin, and Xcode. The one xcode-select points to is used, or
# /Applications/Xcode.app when that is the Command Line Tools; DEVELOPER_DIR
# names another.
set -euo pipefail
cd "$(dirname "$0")"

if [ -z "${DEVELOPER_DIR:-}" ] && ! xcodebuild -version >/dev/null 2>&1; then
  DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
fi
[ -z "${DEVELOPER_DIR:-}" ] || export DEVELOPER_DIR
xcodebuild -version

# the oldest systems of swift/Package.swift
export IPHONEOS_DEPLOYMENT_TARGET=15.0
export MACOSX_DEPLOYMENT_TARGET=12.0

target=$(cargo metadata --format-version 1 --no-deps --locked |
  python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])')
work=$target/xcframework
rm -rf "$work" swift/PeabiruFFI.xcframework swift/Sources/Peabiru/Generated
mkdir -p "$work/headers/PeabiruFFI" swift/Sources/Peabiru/Generated

libraries=()
for triple in aarch64-apple-ios aarch64-apple-ios-sim aarch64-apple-darwin; do
  cargo rustc --release --locked --lib --crate-type staticlib --target "$triple"
  library=$target/$triple/release/libpeabiru_mobile.a
  libraries+=(-library "$library" -headers "$work/headers")
done

# The generator reads the interface from the library (the one of macOS; they
# are all the same). It is a program of its own, not built for release.
generate() {
  cargo run --quiet --locked --features bindgen --bin uniffi-bindgen-swift -- "$library" "$@"
}
generate swift/Sources/Peabiru/Generated --swift-sources
# In a directory with the name of the module, where the compiler looks for it:
# the module maps of two such frameworks in an app would otherwise be one file.
generate "$work/headers/PeabiruFFI" --headers
generate "$work/headers/PeabiruFFI" --modulemap \
  --module-name PeabiruFFI --modulemap-filename module.modulemap

xcodebuild -create-xcframework "${libraries[@]}" -output swift/PeabiruFFI.xcframework
cp LICENSE LICENSE-THIRD-PARTY LICENSE-RUST-CRATES swift/PeabiruFFI.xcframework/
du -sh swift/PeabiruFFI.xcframework/*/
