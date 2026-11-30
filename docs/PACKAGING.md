# Installing and packaging RGDraw

Each script builds a release binary first (`cargo build --release -p rgdraw`)
and puts what it makes in `dist/`. The version comes from the workspace `Cargo.toml`.

## Windows 11

Needs Rust with the Visual Studio C++ build tools (as for any build) and
[Inno Setup 6](https://jrsoftware.org/isdl.php) (free; or `winget install JRSoftware.InnoSetup`).
Close RGDraw, then in the project folder:

    powershell -ExecutionPolicy Bypass -File packaging\windows\build-installer.ps1

Makes:

- `dist\RGDraw-<version>-setup.exe`: the installer. It installs for the
  current user without admin rights (or for all users, chosen on its first
  page), adds a Start menu entry, an optional desktop icon, an optional entry in
  the "Open with" menu for SVG files (your default SVG app is left alone), and an
  uninstaller in Settings > Apps.
- `dist\RGDraw-<version>-windows.zip`: the same program to unzip and run.

`rgdraw.exe` carries the app icon when the Windows SDK's resource compiler is
installed (it comes with the C++ build tools). Without it the build still works
and prints a warning; the window and taskbar icon are set at run time anyway.

Files: `packaging/windows/rgdraw.iss` (Inno Setup script),
`packaging/windows/build-installer.ps1`.

## macOS (11 or later)

Needs Rust and Xcode's command line tools (`xcode-select --install`):

    sh packaging/macos/build-app.sh               # this Mac's processor
    UNIVERSAL=1 sh packaging/macos/build-app.sh   # Apple Silicon and Intel in one

Makes `dist/RGDraw.app` and `dist/RGDraw-<version>-macos.dmg` (drag the app
to Applications). The app has an ad-hoc signature, not an Apple Developer ID one,
so the first launch needs right-click > Open (or System Settings > Privacy &
Security > Open Anyway). Opening a drawing by double-clicking it in Finder isn't
supported (the windowing library doesn't receive Finder's "open" events); use
File > Open or drop the file on the window.

## Linux

For the current user (program in `~/.local/bin`, menu entry, icons):

    sh packaging/linux/install.sh
    sh packaging/linux/install.sh --uninstall

System-wide: `sudo PREFIX=/usr/local sh packaging/linux/install.sh`.

Debian/Ubuntu package:

    cargo install cargo-deb
    cargo deb -p rgdraw        # target/debian/rgdraw_<version>-1_amd64.deb
    sudo apt install ./target/debian/rgdraw_*.deb

## Automatic builds

Pushing a tag such as `v1.0.0` to GitHub runs the `packages` job in
`.github/workflows/ci.yml`: it makes the Windows installer and zip, the macOS
universal .dmg and the Linux .deb, and attaches them to a GitHub release.

## Icons

`packaging/icons/rgdraw.svg` is the source (an original design). The PNGs come
from it with `rsvg-convert -w N -h N`, `rgdraw.ico` from the PNGs with
ImageMagick, and `rgdraw.icns` with `python3 packaging/icons/make_icns.py packaging/icons`.
