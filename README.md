# RGDraw

A free drawing program for Windows, macOS and Linux, modelled on the classic
Micrografx Windows Draw 3.0. Drawings are saved as standard SVG files, so they
open in browsers and other drawing programs too.

![RGDraw with the showcase drawing open](docs/screenshots/rgdraw.png)

## Features

- **Draw 3's tools and keys**: lines, rectangles, rounded rectangles, ellipses,
  polylines, Bezier curves, pies, arcs, freehand and text; select, move,
  resize, rotate, slant, reshape points and curves, smooth/unsmooth,
  connect/disconnect, group, align, order, flip and name.
- **Text**: system fonts, sizes and styles, justification, text boxes that wrap,
  text along a curve, and Convert to Curves. Modern text selection: drag,
  Shift+click, double-click for a word, triple-click for all, and copy and paste
  with other programs.
- **Fills**: solid colours, hatches, bitmap patterns, linear and radial
  gradients, and blends between two shapes.
- **Snapping and alignment guides**: snap to nodes, intersections, midpoints,
  quadrants, tangents, perpendiculars, edges, centres, text baselines, the page
  and the grid; guides that line up edges and centres and match spacing and
  sizes as you move, draw and resize.
- **Files**: SVG in and out, PNG and PDF export, PNG and JPEG pictures placed in
  drawings or pasted from the clipboard (Ctrl+V), printing (Print Page and Print
  View).
- Metric (A4, centimetres) by default; inches and other page sizes available.

![Alignment guides showing equal spacing](docs/screenshots/guides.png)

## Download

Get the latest version from the [Releases page](https://github.com/Rghezzi69/RGDraw/releases):

| System | File | Notes |
|---|---|---|
| Windows 10 and 11 (64-bit) | `RGDraw-<version>-setup.exe` | Installer. Windows may show "Windows protected your PC" because the installer isn't code-signed: choose **More info** > **Run anyway**. |
| Windows (portable) | `RGDraw-<version>-windows.zip` | Unzip and run `rgdraw.exe`. |
| macOS 11 or later | `RGDraw-<version>-macos.dmg` | Drag RGDraw to Applications. It isn't signed with an Apple Developer ID, so open it the first time with right-click > **Open**. |
| Debian, Ubuntu and similar | `rgdraw_<version>-1_amd64.deb` | `sudo apt install ./rgdraw_<version>-1_amd64.deb` |

The Windows version is tested. The macOS and Linux versions are built
automatically but haven't been tested on real machines yet; reports are welcome
in [Issues](https://github.com/Rghezzi69/RGDraw/issues).

## Using it

Help > Help in the program describes every tool, and Help > Keyboard Shortcuts
lists the keys (Draw 3's keys, such as F2 Select All, Alt+Backspace Undo,
Shift+F4 Print). Preferences > Snapping and Guides sets up snapping; Preferences >
Undo switches from Draw 3's one-level undo to multi-level undo.

## Building from source

Install [Rust](https://rustup.rs) (on Windows, with the Visual Studio C++ build
tools when rustup asks), then:

    git clone https://github.com/Rghezzi69/RGDraw.git
    cd RGDraw
    cargo run --release -p rgdraw [drawing.svg]

The first build downloads and compiles about 400 crates, which takes a few
minutes. On Linux, install the windowing headers first, e.g. on Debian/Ubuntu:

    sudo apt install libxkbcommon-dev libwayland-dev

Installers: see [docs/PACKAGING.md](docs/PACKAGING.md). Tests:
`cargo test --workspace`.

Rendering uses OpenGL on Windows and wgpu elsewhere (Metal on macOS, Vulkan or
OpenGL on Linux), falling back to OpenGL if wgpu can't start.
`RGDRAW_RENDERER=glow` or `=wgpu` overrides the choice.

## Project layout

- `crates/app`: the program (eframe/egui)
- `crates/core`: document model, editing, snapping, guides, SVG reader and writer
- `crates/render`: renderer (tiny-skia), text engine, PNG/PDF export, printing helpers
- `crates/lh5`: an LHA decoder used during research, not needed by the program
- `docs/`: [specification](docs/SPEC.md), [roadmap](docs/ROADMAP.md),
  [file format](docs/FORMAT.md), [packaging](docs/PACKAGING.md)
- `packaging/`: icons and installer scripts
- `samples/`: example drawings

## Licence

RGDraw is free software, licensed under either the [MIT licence](LICENSE-MIT) or
the [Apache Licence 2.0](LICENSE-APACHE), at your option.

Micrografx and Windows Draw are trademarks of their respective owners. RGDraw is
an independent project, not affiliated with or endorsed by them. It was written
from a description of how Draw 3 behaves; it contains no Micrografx code, help
text, icons, clip art or fonts.
