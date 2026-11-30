#!/bin/sh
# Builds dist/RGDraw.app and dist/RGDraw-<version>-macos.dmg.
# Run on a Mac with Rust installed (and Xcode's command line tools:
# xcode-select --install).
#   sh packaging/macos/build-app.sh             # for this Mac's processor
#   UNIVERSAL=1 sh packaging/macos/build-app.sh # Apple Silicon and Intel in one
set -eu
cd "$(dirname "$0")/../.."
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
echo "Building RGDraw $VERSION ..."

if [ "${UNIVERSAL:-0}" = 1 ]; then
    rustup target add aarch64-apple-darwin x86_64-apple-darwin
    cargo build --release -p rgdraw --target aarch64-apple-darwin
    cargo build --release -p rgdraw --target x86_64-apple-darwin
    mkdir -p target/universal
    BIN=target/universal/rgdraw
    lipo -create -output "$BIN" \
        target/aarch64-apple-darwin/release/rgdraw target/x86_64-apple-darwin/release/rgdraw
else
    cargo build --release -p rgdraw
    BIN=target/release/rgdraw
fi

APP=dist/RGDraw.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/rgdraw"
cp packaging/icons/rgdraw.icns "$APP/Contents/Resources/rgdraw.icns"
sed "s/@VERSION@/$VERSION/g" packaging/macos/Info.plist > "$APP/Contents/Info.plist"
# An ad-hoc signature: required to run on Apple Silicon. It isn't an Apple
# Developer ID signature, so the first launch needs right-click > Open.
codesign --force --deep --sign - "$APP"

DMG="dist/RGDraw-$VERSION-macos.dmg"
STAGE=$(mktemp -d)
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
rm -f "$DMG"
hdiutil create -volname RGDraw -srcfolder "$STAGE" -ov -format UDZO "$DMG"
rm -rf "$STAGE"
echo "Done: $APP and $DMG"
