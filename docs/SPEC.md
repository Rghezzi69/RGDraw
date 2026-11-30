# Draw 3 clone: functional specification

Source: the 267 unique topics (about 450 including popups) of the Micrografx
Windows Draw 3.0 help file, recovered from the user's own installation disks.
This document is written in our own words as a behavioural spec. The original
help text, icons, clip art and fonts are Micrografx material and must not be
shipped with the clone. They stay private reference material.

## 1. Object model

Everything in a drawing is a **symbol**. Symbol kinds:

| Kind | Created with | Notes |
|---|---|---|
| Line | Line tool | Straight segment |
| Rectangle | Rectangle tool | |
| Rounded rectangle | Rounded Rectangle tool | Corner radius editable with Reshape Corners |
| Ellipse | Ellipse tool | Holding Ctrl while dragging gives a circle |
| Polyline / polygon | Polyline tool | Point list, open or closed |
| Curve | Curve tool | Bezier path; points can be smooth or cusp |
| Pie, Arc | Pie / Arc tools | Defined by an ellipse plus two angles |
| Freehand | Freehand tool | Sampled points, smoothed to a curve |
| Text | Text tool | Placed in the drawing area or via a Text Editor window |
| Group | Arrange > Group | Nestable; Ungroup breaks it apart |
| Bitmap | Import | Raster image placed as a symbol |

Per-symbol attributes: line color, line width, line style, line ends (start and end
styles), line cap (round, square, flat), line join (round, mitre, bevel), fill
kind (unfilled, solid, hatch, bitmap pattern, gradient), fill color, background
color (opaque or transparent), name, z-order, transform (rotate, slant, flip).

### Defaults (from the help file)
- Line color black, width hairline, style solid, ends none
- Fill color black, fill pattern unfilled
- Background white, transparent; text color black
- Cap and join default to round; mitre joins sharper than 11 degrees fall back to bevel
- Handle size medium (small/large available)
- Each dialog has a Save option that stores its values as new defaults

## 2. Menus and commands

**File**: New, Open, Save, Save As, Recall, ClipArt, Import, Export, Print,
Printer Setup, Exit.
**Edit**: Undo, Cut, Copy, Paste, Delete, Duplicate, Select All.
Undo reverses only the last change to a symbol and must be used immediately;
choosing Undo again undoes the undo. It does not cover view changes or File-menu
actions, and is disabled when the last action can't be reversed.
**Change**:
- Align: left, center, right, top, middle, bottom, page center, page middle, to ruler
- Arrange submenu: Group and Ungroup (combine or split symbols, including text);
  Connect (joins open symbols end-to-nearest-end, closes an open symbol, and fills
  it with the current color, pattern or gradient); Disconnect (splits connected
  symbols and removes the fill). Closed symbols can be combined into one symbol.
- Order (to front, to back), Flip (horizontal, vertical), Background
- Convert to Curves: text to outlines
- Fit Text to Curve; Justification; Paragraph (text margins)
- Name (symbol names); Blend (2 symbols, 1 to 100 steps, optional Reverse Points)
**Colors**: Edit color, Delete, Reset, Open Palette, Save Palette (palette files).
**Preferences**: Handles (size), Auto Scroll, Page (size, orientation, margins,
Reduce to Fit), Rulers (inches or centimetres, divisions, snap to rulers, grid).
**Help**: contents and topic help.

### Tool palettes
- **Draw tool**: line, rectangle, rounded rectangle, ellipse, curve, polyline,
  pie, arc, freehand
- **Pointer tool**: select, rotate, slant, reshape points, reshape Bezier,
  smooth, unsmooth. Point editing: select, move, add, delete, duplicate,
  cut a symbol in two, form cusps
- **Text tool**: text cursor; fonts, sizes, styles
- **Color tool**: fill, line color, background color; fill styles
  (hatch, bitmap, gradient, solid, unfilled); line styles
  (invisible, hairline, 5 points wide, custom width, ends)
- **View tools**: zoom, actual size, view page, previous view, redraw

## 3. Keyboard shortcuts (all listed in the help file)

| Command | Key | Command | Key |
|---|---|---|---|
| Select All | F2 | Group | F5 |
| Redraw | F3 | Ungroup | Shift+F5 |
| Print View | F4 | Flip Horizontally | F7 |
| Print Page | Shift+F4 | Flip Vertically | Shift+F7 |
| Save | Ctrl+S | Move to Back | F9 |
| Duplicate | Ctrl+D | Move to Front | Shift+F9 |
| Undo | Alt+Backspace | Connect | F11 |
| Cut | Shift+Del | Disconnect | Shift+F11 |
| Copy | Ctrl+Ins | Name | F12 |
| Paste | Shift+Ins | Zoom | Ctrl+Z |
| Delete | Del | View Previous | Ctrl+V |
| Align to Ruler | Ctrl+F2 | Align Left / Center / Right | Ctrl+F3 / F5 / F7 |
| Align Top / Middle / Bottom | Ctrl+F4 / F6 / F8 | Align Page Center / Middle | Ctrl+F9 / F10 |

The clone should add the modern equivalents (Ctrl+C, Ctrl+V, Ctrl+X, Ctrl+Z)
alongside these, as an option.

## 4. File formats

**Native format: SVG.** Drawings are saved and opened as SVG files. No .DRW
support is planned, so the Micrografx binary format is out of scope.

Mapping notes (to be settled during design):
- Symbols map to SVG elements: line, rect (with rx/ry for rounded corners),
  ellipse, polyline/polygon, path (Bezier, pie and arc), text, g (group), image.
- Draw-specific data that SVG has no equivalent for (symbol names, blend
  parameters, text-on-curve settings, connect state, palette) is stored in a
  namespaced metadata attribute set so it round-trips and other SVG editors
  ignore it. Plain SVG from other tools must also open.
- Line cap and join, mitre limit, gradients and hatch (as patterns) all have
  direct SVG equivalents.

Export: PNG, PDF, EPS (new additions, chosen for modern use). Import: SVG,
PNG/JPEG/TIFF bitmaps. Older vector formats listed in the original help
(CGM, GEM, PICT, WMF and so on) are optional later extras.

## 5. Behaviours worth getting right

- Blend interpolates between two selected symbols in 1 to 100 steps
- Snap to Rulers snaps to ruler divisions; Align > To Ruler fixes existing symbols
- Text can follow a curve (Fit Text to Curve) and convert to outlines
- Gradients and hatches are fill styles with their own editor dialogs
- Auto Scroll pans the view when dragging near the window edge
- Palettes are separate files that can be opened and saved
- ClipArt browser: searchable by subject and filename, with previews
