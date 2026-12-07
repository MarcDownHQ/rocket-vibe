#!/usr/bin/env bash
# Builds rv-ffi (static library for the app, dynamic one for the bindings'
# metadata) and writes its Swift bindings and C header into the package.
set -euo pipefail
cd "$(dirname "$0")/../.."
# The package's platform: C code built by crates otherwise targets the SDK's version.
export MACOSX_DEPLOYMENT_TARGET=15.0
# RV_FFI_PROFILE=dev: a debug library, quicker to build for checks.
profile=${RV_FFI_PROFILE:-release}
cargo build --locked --profile "$profile" -p rv-ffi --lib
dir=${CARGO_TARGET_DIR:-target}/$([ "$profile" = dev ] && echo debug || echo "$profile")
dylib=$dir/librv_ffi.so
if [ -f "$dir/librv_ffi.dylib" ]; then dylib=$dir/librv_ffi.dylib; fi
out=$(mktemp -d)
cargo run --locked --profile "$profile" -q -p rv-ffi --bin uniffi-bindgen-swift -- --swift-sources --headers "$dylib" "$out"
mkdir -p macos/Sources/rv_ffiFFI/include macos/Sources/RocketVibeCore
cp "$out/rv_ffiFFI.h" macos/Sources/rv_ffiFFI/include/
cp "$out/rv_ffi.swift" macos/Sources/RocketVibeCore/
rm -rf "$out"
echo "$dir"
