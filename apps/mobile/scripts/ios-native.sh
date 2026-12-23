#!/usr/bin/env bash
# "prepare" runs before pod install. Xcode invokes "build" for its actual SDK;
# "compile <target>" does its Rust part alone, ahead of Xcode.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
export IPHONEOS_DEPLOYMENT_TARGET=16.4
export CARGO_TARGET_DIR="$PWD/native-ios/target"
unset SDKROOT CFLAGS CXXFLAGS LDFLAGS CC CXX LD AR
compile() { cargo build --manifest-path native-ios/Cargo.toml --locked --release --target "$1"; }
case "${1:-prepare}" in
  prepare)
    export CARGO_PROFILE_DEV_DEBUG=0
    cargo build --manifest-path ../../crates/rv-crypto-mobile/Cargo.toml --features bindgen --locked
    bindings="$PWD/modules/crypto-native/ios/Generated"
    (cd ../../crates/rv-crypto-mobile && "$CARGO_TARGET_DIR/debug/mobile-bindgen" generate --library "$CARGO_TARGET_DIR/debug/librv_crypto_mobile.dylib" \
      --language swift --out-dir "$bindings" --no-format)
    node ../../scripts/sounds/generate.mjs --out modules/voice/ios/Generated
    mkdir -p modules/whatsapp/ios/Generated
    ../../crates/rv-whatsapp/engine/licenses.sh aarch64-apple-ios "$PWD/native-ios" > modules/whatsapp/ios/Generated/rv-whatsapp-licenses.txt
    ;;
  compile) compile "${2:?usage: ios-native.sh compile <target>}" ;;
  build)
    archives=()
    for arch in $ARCHS; do
      case "$PLATFORM_NAME:$arch" in
        iphoneos:arm64) target=aarch64-apple-ios ;;
        iphonesimulator:arm64) target=aarch64-apple-ios-sim ;;
        iphonesimulator:x86_64) target=x86_64-apple-ios ;;
        *) echo "Unsupported iOS architecture: $PLATFORM_NAME $arch" >&2; exit 1 ;;
      esac
      compile "$target"
      archives+=("$CARGO_TARGET_DIR/$target/release/librv_ios.a")
    done
    xcrun lipo -create "${archives[@]}" -output "$PODS_CONFIGURATION_BUILD_DIR/librv_ios.a"
    ;;
  *) exit 2 ;;
esac
