#!/bin/sh
# Installs RGDraw for the current user (or system-wide with PREFIX=/usr/local
# and sudo): the program, a menu entry and icons.
#   sh packaging/linux/install.sh               # build if needed, install to ~/.local
#   sudo PREFIX=/usr/local sh packaging/linux/install.sh
#   sh packaging/linux/install.sh --uninstall
set -eu
cd "$(dirname "$0")/../.."
PREFIX="${PREFIX:-$HOME/.local}"
SIZES="16 32 48 64 128 256 512"

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$PREFIX/bin/rgdraw" "$PREFIX/share/applications/rgdraw.desktop" \
        "$PREFIX/share/icons/hicolor/scalable/apps/rgdraw.svg"
    for s in $SIZES; do rm -f "$PREFIX/share/icons/hicolor/${s}x${s}/apps/rgdraw.png"; done
    command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t "$PREFIX/share/icons/hicolor" || true
    echo "Removed RGDraw from $PREFIX (your preferences in ~/.config/rgdraw are kept)"
    exit 0
fi

if [ ! -x target/release/rgdraw ]; then
    cargo build --release -p rgdraw
fi
install -Dm755 target/release/rgdraw "$PREFIX/bin/rgdraw"
install -Dm644 packaging/linux/rgdraw.desktop "$PREFIX/share/applications/rgdraw.desktop"
install -Dm644 packaging/icons/rgdraw.svg "$PREFIX/share/icons/hicolor/scalable/apps/rgdraw.svg"
for s in $SIZES; do
    install -Dm644 "packaging/icons/rgdraw-$s.png" "$PREFIX/share/icons/hicolor/${s}x${s}/apps/rgdraw.png"
done
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$PREFIX/share/applications" || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t "$PREFIX/share/icons/hicolor" || true
echo "Installed RGDraw to $PREFIX/bin (menu entry: Graphics > RGDraw)"
case ":$PATH:" in *":$PREFIX/bin:"*) ;; *) echo "Note: $PREFIX/bin isn't on your PATH" ;; esac
