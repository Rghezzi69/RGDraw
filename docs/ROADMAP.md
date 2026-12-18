# Roadmap: a cross-platform Draw 3 clone in Rust

Target: Windows 11, Linux and macOS from one Rust codebase.
Approach: clean-room rewrite. The native file format is **SVG**, so no
reverse engineering of Micrografx file formats is needed. The application is new
code written from the behavioural spec in SPEC.md. No Micrografx code, clip art, fonts, icons or help
text ships with the clone.

## Status

| Phase | What | State |
|---|---|---|
| 0 | LH5 decoder (Rust, no dependencies), tested against the real DRAW.HLP slice | **Done**: output hash matches the Python reference |
| 0 | Functional spec from the help file | **Done** (SPEC.md) |
| 1 | SVG model: document structure, SVG reader and writer, round-trip of Draw-specific settings | **Done** (`crates/core`, format in FORMAT.md) |
| 2 | Geometry and rendering (Bezier, strokes, fills) | **Done**: every symbol kind including text (`crates/render`), matches Chrome and rsvg |
| 3 | GUI shell (window, canvas, menus, tool palettes) | **Done** (`crates/app`) |
| 4a | Drawing tools, selection, move/resize, undo, Edit menu, Align/Group/Order/Flip/Name | **Done** (`crates/core/src/edit.rs`, `crates/app/src/editor.rs`) |
| 4b | Rotate, Slant, Reshape points and Bezier, Smooth/Unsmooth, Connect/Disconnect | **Done** (`crates/core/src/reshape.rs`, `crates/app/src/editor/pointer.rs`) |
| 5a | Text engine with system fonts, Text tool, fonts/sizes/styles, justification, Convert to Curves | **Done** (`crates/render/src/text.rs`, `crates/app/src/editor/text_tool.rs`) |
| 5b | Fit Text to Curve, Paragraph (text margins) | **Done** |
| 6 | Fills: hatch, bitmap, gradient, blend (editor dialogs; rendering already works) | **Done** (`crates/core/src/blend.rs`, `crates/app/src/fills.rs`) |
| 7 | Export PNG and PDF; import PNG and JPEG (EPS and SVG import dropped) | **Done** (`crates/render/src/export.rs`, `import.rs`) |
| 7+ | Additions beyond Draw 3 (after TraceDraw): A4/cm defaults, snapping, alignment guides | **Done** (`crates/core/src/snap.rs`, `guides.rs`, `crates/app/src/assist.rs`) |
| 8 | Printing, packaging for 3 OSes (no clip-art browser) | **Done** (`crates/app/src/print*`, `crates/render/src/print.rs`, `packaging/`, docs/PACKAGING.md) |

## Windows status (November 2026)

The first Windows 11 build compiled cleanly (release build, about 15 minutes from
scratch). wgpu crashed on start-up with an access violation on that PC under both
DirectX 12 and Vulkan; OpenGL runs, so Windows now uses OpenGL by default. Worth
revisiting with a newer wgpu or graphics driver. macOS is still untested.

## Blockers

- **crates.io: resolved** (November 2026). `kurbo` 0.13, `tiny-skia` 0.12 and
  `eframe`/`egui` 0.37 download and build, so the proposed stack is now confirmed.
- **Windows and macOS builds can't be checked in this workspace.** Rust's own
  download server (static.rust-lang.org) is still blocked, so the Windows and macOS
  standard libraries can't be installed for a cross-check. Nothing in our code is
  platform-specific and every dependency supports all three systems, but the
  first real check is `.github/workflows/ci.yml` (tests, clippy and a release
  build on Windows, macOS and Linux, with the binaries as downloadable artifacts).

## Phase 1: what's done

- Document model (`model.rs`): every symbol kind in SPEC.md, the full line and fill
  attribute set, page, margins, rulers, palette, names, blend and connect state.
  Coordinates are px (1/96 inch), y down, angles in degrees clockwise.
- SVG writer: plain SVG that browsers, Inkscape and rsvg display; checked by
  rendering `samples/showcase.svg` with our renderer, rsvg-convert and Chrome
  (identical apart from text, which our renderer doesn't draw yet).
- SVG reader: our own files back exactly (writing, reading and writing again gives
  identical bytes), plus SVG from other programs: Inkscape, Illustrator class-based
  CSS, `<use>`/`<symbol>`, nested `<svg>`, viewBox scaling, units, gradients with
  href chains. Unsupported features (clip paths, masks, filters, foreign markers
  and patterns) are skipped with a readable note instead of failing.
- Palette files: GIMP `.gpl` (read and write), since Draw's own format isn't documented.
- 25 tests in core, 8 in render (38 in core after phase 4a).

## Phase 3: what's done

- Window with Draw's menus: File, Edit, Change (with Align, Arrange, Order, Flip
  submenus), Colors, Preferences, Help. Items for later phases are shown greyed out
  with a tooltip naming the phase.
- Tool palettes: Pointer (7 tools), Draw (9), Text, View (zoom tool plus Actual
  Size, View Page, Previous View, Redraw), with our own vector icons.
- Colour bar: fill, line and background targets, fill style (unfilled, solid,
  6 hatches, pattern, gradient), line width, dash and line ends, palette swatches.
  These set the style new symbols will get once drawing exists.
- Canvas: page with shadow and margin guides, rulers in inches or centimetres
  with pointer markers, optional grid, rendered drawing (cached; re-rendered only
  when the view or document changes), text overlaid with egui's fonts.
- Navigation: wheel scrolls, Ctrl+wheel or pinch zooms at the pointer, middle-drag
  or Space+drag pans, zoom tool (click, Shift+click, drag an area), view history.
- Files: New, Open, Save, Save As with native dialogs, drag-and-drop, command-line
  argument, "Save changes?" on New/Open/Exit/window close, import notes window.
- Dialogs: Page (sizes, orientation, margins, reduce to fit), Rulers (units,
  divisions, rulers, snap, grid), Edit Color, keyboard shortcuts, help, about.
- Keys: Ctrl+N/O/S, Ctrl+Shift+S, F3, Ctrl+=/-, and the classic Ctrl+Z (zoom tool)
  and Ctrl+V (previous view), switchable to a modern scheme in Preferences.
- Tested by driving the app under Xvfb with synthetic mouse and keyboard input, on
  both the wgpu and OpenGL renderers.

## Phase 4a: what's done

- All nine Draw tools: Line, Rectangle, Rounded rectangle, Ellipse (Ctrl gives
  45° lines, squares and circles), Polyline and Curve (click points; double-click
  or Enter finishes; clicking the first point closes; Backspace removes a point;
  Esc cancels), Pie and Arc (drag the ellipse, then click the start and end of the
  edge), Freehand (drag; the stroke is simplified and smoothed).
- New symbols take the colour bar's settings and stay selected, so a colour picked
  straight afterwards changes them, as in Draw. Changing any colour-bar setting with
  symbols selected restyles them (undoably).
- Select tool: click, Shift+click to add or remove, drag a box (selects symbols
  wholly inside), drag to move, eight handles to resize (Ctrl on a corner keeps
  proportions; dragging past the opposite side flips), arrow keys nudge.
- Edit: Undo, Redo (multi-level mode), Cut, Copy, Paste, Delete, Duplicate, Select All.
- Change: Align (all eight plus To Ruler), Group, Ungroup, To Front, To Back,
  Flip horizontal and vertical, Name.
- Snap to Rulers applies to drawing, moving and resizing. Auto Scroll pans while
  dragging near the window edge.
- Every key in SPEC section 3 except Connect/Disconnect (4b) and printing (8), plus
  the modern Ctrl+Z/Y/X/C/V/A scheme as an option.
- Undo: Draw's rule by default (last change only, Undo again redoes it), or
  multi-level undo with Redo under Preferences > Undo. Undo restores the selection too.
- 13 new core tests (hit testing, order, grouping, flip, align, shape creation,
  curve fitting, both undo modes), and the GUI was exercised end to end with
  synthetic mouse and keyboard input.

Bugs found and fixed while testing: egui treats any two clicks within 0.3 s as a
double-click wherever they land, which ended polylines early (we now require both
clicks in the same place); open shapes were being filled; moving lagged behind the
pointer while auto scroll was panning; Enter didn't close the Name dialog.

## Phase 4b: what's done

- Rotate tool: drag to rotate the selection about its centre (Ctrl: 15° steps).
- Slant tool: drag to lean the selection about its centre; the first movement picks
  sideways or up-and-down, and the grabbed point follows the pointer (Ctrl: 15° steps).
- Reshape Points: drag points of lines, polylines, curves and freehand shapes;
  click the outline to add a point (shape unchanged); right-click a point to delete,
  duplicate, cut the symbol there, smooth or unsmooth it; Del and Ins act on the
  picked point. Rounded rectangles get a corner-radius handle, pies and arcs a handle
  for each angle. Snap to rulers applies.
- Reshape Bezier: the same plus control handles. Round (smooth) points keep both
  handles in line; Ctrl+drag breaks a point into a sharp corner.
- Smooth / Unsmooth: click a point, or the outline to do every point. Smoothing a
  polyline turns it into a curve.
- Connect (F11): selected open symbols are joined end to nearest end (reversing
  pieces as needed, bridging gaps with straight lines, merging ends that meet),
  closed, and filled with the current fill. Selected closed symbols become extra
  subpaths with even-odd filling, so they cut holes. Disconnect (Shift+F11) splits
  the result back into one symbol per subpath, reopening the chain and removing its fill.
- Symbols keep their kind where they can: a line stays a line, a polyline stays a
  polyline until it gains curve handles, and a straight 2-point polyline becomes a line.
- 10 new core tests (path conversion, inserting without changing shape, smooth
  handles, cutting, rectangle corners, pie angles, Connect with a hole, Disconnect),
  and every tool was exercised in the running app.

## Phase 5a: what's done

- Text engine (`crates/render/src/text.rs`): reads the fonts installed on the system
  (fontdb), shapes text with rustybuzz (kerning, ligatures and non-Latin scripts work)
  and draws the glyph outlines like any other shape, so text now takes gradients,
  hatches and outlines, sits in its proper place in the stacking order, mirrors when
  flipped, and appears in `dcrender` PNGs. Font lists are matched the CSS way
  (first installed family wins; serif, sans-serif, monospace, cursive and fantasy map
  to common installed faces). A missing bold face is imitated by thickening, a
  missing italic by slanting. egui's bundled Ubuntu Light is the last resort.
- The model asks the text engine for real text bounds (a small hook in `rgdraw-core`),
  so selecting and hit-testing text match what is drawn.
- Text tool: click to start typing (baseline at the click), Enter for a new line,
  arrows, Home/End, Backspace/Delete; click existing text to edit it at that spot;
  Esc or a click elsewhere finishes; text left empty is removed. Undoable.
- Text controls in the colour bar: font (generic names plus every installed family),
  size in points, bold, italic, underline, left/centre/right. They apply to new
  text and to the text being edited or selected, and show that text's settings.
- Change > Justification keeps the text in place (the anchor moves to the matching
  edge). Change > Convert to Curves turns text into an editable curve.
- Our renderer and Chrome now produce matching images of `samples/showcase.svg`,
  text included.
- 6 text-engine tests and 1 editor test.

## Phase 5b: what's done

- Change > Fit Text to Curve: select a text and a shape (curve, polyline, line, arc,
  pie, ellipse, rectangle...). The text takes the shape's outline as its path and
  the shape is removed. Justification places the text at the start, middle or end
  of the path; glyphs follow the curve and turn with it, and those that fall off the
  end aren't drawn (as in SVG). Choosing the item again (it reads Unfit Text from
  Curve) straightens the text and puts the shape back as a hairline curve.
- Text on a curve is saved as standard SVG `<textPath>` and looks the same in
  Chrome as in RGDraw (`samples/text.svg`). Text-on-path SVGs from Inkscape and
  others now open as text on a path instead of plain text.
- Change > Paragraph: wrap width (in ruler units) and line spacing. Dragging a box
  with the Text tool creates text that wraps at the box's width. Lines break at
  spaces; a word longer than the width keeps a line to itself.
- Wrapped text is saved as one `<tspan>` per visible line, so other programs show the
  same line breaks; continuation lines are marked `draw:soft` so RGDraw rejoins
  them into paragraphs when it opens the file.
- Caret movement follows the wrapped lines (Up/Down) and runs along the curve for
  fitted text.
- 2 new text-engine tests (wrapping, path layout), 3 SVG tests (round trip, soft
  breaks, Inkscape textPath) and 1 editing test (fit/unfit).

## Phase 6: what's done

- Fill editors, opened from the colour bar's fill list (Hatch..., Bitmap
  pattern..., Gradient...) or its Edit... button, each with a live preview drawn by
  the real renderer over stripes, so the effect of an opaque or transparent
  background is visible:
  - Hatch: the six styles, line colour, background colour, opaque or transparent.
  - Bitmap pattern: an 8x8 grid to click, presets, invert, clear, colours.
  - Gradient: linear (angle) or radial (centre, radius, highlight position), any
    number of colour stops with positions, add/remove/reverse, presets.
  OK applies the fill to new symbols and to the selection (undoable).
- Change > Background: background colour and opaque/transparent for the selection.
- Change > Blend: two symbols, 1 to 100 steps, Reverse Points. The outlines are
  matched segment for segment (closed outlines are densified to at least 16
  segments, run the same way round and started at the best-matching point about
  their own centres, so shapes far apart don't twist). Colours, line widths and
  gradients are interpolated. The result is a blend group (the two originals plus
  the steps); Ungroup to edit the steps.
- Bug fixed: ellipse outlines weren't closed (a kurbo detail), which made Connect
  treat ellipses as open shapes and left a seam in ellipse outlines at 3 o'clock.
- 6 blend tests and 1 outline test.

### 1.1.0: clipboard keys and pasting pictures

- Ctrl+X, Ctrl+C and Ctrl+V cut, copy and paste in both key schemes. Draw 3 used
  Ctrl+V for View Previous, so in the Classic scheme they did nothing (or changed
  the view); View Previous is still on the View menu. Draw 3's Shift+Del,
  Ctrl+Ins and Shift+Ins still work. The Edit menu shows the Ctrl keys.
- Paste (menu or keys) takes a picture from the system clipboard when there is
  one: it is placed at its natural size at 96 dpi (shrunk to fit inside the page
  margins if bigger), centred in the window, selected and named "Pasted
  picture", and stored inside the drawing as PNG, like File > Import.
- Whatever was copied last is pasted: copying RGDraw objects clears the system
  clipboard, so an older picture can't come back. On Windows the clipboard's PNG
  or bitmap (DIBV5) format is read, which covers the Snipping Tool, screenshots,
  Paint, browsers and Office.
- Checked here with a stand-in program serving a PNG on the X clipboard: picture
  pasted, then copy in RGDraw took the clipboard and the next paste was RGDraw's.

### Release 1.0.0: renamed RGDraw, published on GitHub

- The app is now called RGDraw (program `rgdraw`, crates `rgdraw-core` and
  `rgdraw-render`); repository github.com/Rghezzi69/RGDraw. The SVG namespace
  `urn:drawclone:svg:1` is unchanged so existing drawings keep their settings.
- Preferences move to an `RGDraw` (Windows, macOS) or `rgdraw` (Linux) settings
  folder; the old drawclone settings are read once if the new file doesn't exist.
- Licence files (MIT or Apache-2.0, copyright "the RGDraw authors"), a public
  README with screenshots, and RELEASE_NOTES.md for the GitHub release.
- A `v*` tag builds the Windows installer and zip, the macOS .dmg and the Linux
  .deb, and puts them in one draft release to check before publishing.

### Text selection (done, after TraceDraw)

- Text tool: click places the caret; drag across text (or Shift+click) selects
  part of it; double-click selects a word (or a run of spaces, or one
  punctuation mark), triple-click all of it (each click within 0.5 s and 5 px
  of the last). Dragging that starts on text
  selects text; dragging on empty canvas still draws a paragraph box.
- Select tool: double-clicking text edits it with the word selected and
  switches to the Text tool; a third click selects all of it.
- Keys: Shift+arrows/Home/End extend; Ctrl+arrows move by word (Ctrl+Backspace
  and Ctrl+Del delete a word); Ctrl+Home/End go to the start/end; Ctrl+A selects
  all; typing, Enter, Backspace and Delete replace the selection; Ctrl+C/X/V
  (and Ctrl+Ins, Shift+Del, Shift+Ins) use the system clipboard, so text can be
  copied to and from other programs. Pasted line breaks start new lines.
- The selection is highlighted (also on text along a curve); the caret is hidden
  while there is a selection.

### Phase 8 (done): printing and packaging

- File > Print (Shift+F4; Ctrl+P too) prints the page: actual size with the
  page's corner on the sheet's corner, or shrunk into the printable area when
  Preferences > Page > Reduce to Fit is on and the page doesn't fit. Print View
  (F4) prints the area in the window, as large as fits. Printer Setup picks the
  printer. Alt+F4 is left to the system (Close).
- Windows: the system Print / Print Setup dialogs (PrintDlgW). The first time,
  and whenever the drawing's page size changes, the paper size (A3, A4, A5,
  Letter, Legal, Tabloid) and orientation are set to match it; choices made in
  the dialog are kept for later jobs. The page is rendered with our renderer at
  the printer's resolution (e.g. 600 dpi) in strips of about 24 MB and sent with
  StretchDIBits; blank strips are skipped. Copies and collation are left to the
  driver.
- Linux and macOS: our dialog (printers from `lpstat`, the default preselected,
  copies), then a vector PDF (the same as File > Export) goes to `lp` with
  `media=` for standard sizes and `print-scaling=none/auto`, or `fit` for Print
  View (whose PDF holds just the window's area).
- Checked: the Windows code type-checks against the real Windows API (the
  workspace builds for x86_64-pc-windows-msvc and aarch64-apple-darwin here, with
  the standard library built from source); the CUPS path was driven end to end
  with stand-in `lpstat`/`lp` commands (arguments and PDFs checked). Printing
  confirmed on a real printer under Windows 11 (30 Nov 2026); Linux/macOS CUPS
  printing not yet tried on real hardware.
- Packaging (docs/PACKAGING.md): an original app icon (SVG, PNGs, .ico, .icns),
  set as the window icon on all systems and embedded in rgdraw.exe; Windows
  Inno Setup installer (per-user by default, optional "Open with" entry for SVG)
  and portable zip; macOS .app and .dmg (ad-hoc signed, optionally universal);
  Linux install script, menu entry and a .deb (built and installed here).
  Tagged releases build all of them on GitHub.
- Version 0.8.0.

### Additions beyond Draw 3 (done)

Asked for by the user; modelled on TraceDraw's Options > Snapping and Options >
Alignment Guides pages.

- Defaults: new drawings are A4 portrait with 1.25 cm margins, rulers in
  centimetres (10 divisions). Foreign SVGs without `draw:units` use cm unless
  their width is given in inches.
- Grid: its own spacing (default 5 mm or 1/4 inch), separate from the ruler
  divisions; Preferences > Rulers and Grid. Show grid and Snap to grid are saved
  with the drawing (`draw:grid-spacing`), as Draw's ruler settings were.
- Preferences > Snapping and Guides (also: click the status bar):
  - Snapping: Snap to objects (Alt+Z), Snap to page (corners, edge midpoints,
    centre, margins), radius in screen pixels, Snap to grid, Snap to pixels,
    snap marks with a screen tip ("Midpoint of Rectangle"). Modes: Node,
    Intersection, Midpoint, Quadrant, Tangent, Perpendicular (these two from the
    start of the line or shape being drawn), Edge, Centre, Text baseline.
  - Alignment Guides (Shift+Alt+A): while moving, drawing and resizing, edges and
    centres line up with other symbols and with the page's edges, centre and
    margins; equal spacing (centred between neighbours, or repeating an existing
    gap); equal widths and heights while drawing and resizing; optional margin
    lines outside/inside symbols; the selection as one or each selected symbol;
    colour and line style.
- Precedence: a point on a symbol or the page within the radius, then guides,
  then the grid, then whole pixels. A move carries the selection's own snap
  point nearest the grab (a corner, a midpoint...) onto the target.
- Not done from TraceDraw's page: guidelines (none exist yet) and the baseline
  grid.
- These settings (and Handles, Auto Scroll, Shortcut keys, Undo) are kept in a
  settings file: `%APPDATA%\RGDraw\settings.txt` on Windows,
  `~/Library/Application Support/RGDraw/` on macOS, `~/.config/rgdraw/`
  on Linux.
- 13 core tests (snapping, guides) and 2 settings tests.

### Phase 7 (done): export and picture import

Scope as agreed: export to PNG and PDF only; import PNG and JPEG only.

- File > Import (or drop a .png/.jpg/.jpeg on the window): the picture is placed
  at its natural size at 96 dpi, shrunk to fit inside the margins if needed,
  centred on the page, selected, and named after the file. It is embedded as a
  data URI, so the .svg stays self-contained. Dropping an .svg still opens it.
- File > Export: PNG (whole page, drawing only or selection only; 72 to 2400 dpi,
  default 300; white or transparent background; the pixel size is shown; limit
  20,000 pixels a side) or PDF (whole page, vectors, fonts embedded as subsets,
  JPEGs passed through without re-encoding). Settings are remembered.
- PDF goes SVG -> usvg -> svg2pdf. svg2pdf 0.13 scales gradients wrongly when its
  dpi isn't 72, so the exporter writes the SVG with the page size in points and
  uses 72 dpi. Checked against our renderer, Chrome, poppler and PDFium.
- `dcrender in.svg out.pdf` also works from the command line.
- 4 export/import tests.

## Decisions taken where the help file is silent

Each is easy to change later.

- Line ends: none, arrow, open arrow, circle, square, sized at 4x the line width.
- Hairline = SVG `vector-effect="non-scaling-stroke"` at 1 px.
- Draw's 11° mitre rule = SVG mitre limit 10.43.
- Hatches and bitmap patterns use an 8 px (1/12 inch) tile.
- Dash patterns are multiples of the line width (dash 6-3, dot 1-2, ...).
- Default font: `sans-serif`, 12 pt.
- Default palette: our own 48 colours (8 greys plus 5 tints of 8 hues).
- Actual Size = one page px per screen point, which is true size at 100% display scaling.
- Pie and Arc: drag out the ellipse, then click the start and end angles (clockwise).
- New open symbols (line, open polyline or curve, arc, freehand) are always unfilled,
  matching Draw's rule that only Connect fills an open symbol.
- Unfilled closed shapes are picked by their outline only, so you can click through them.
- Box selection takes symbols wholly inside the box.
- Rounded rectangles start with a 1/8 inch corner radius.
- Duplicate offsets the copy 1/8 inch right and down; Paste puts it back in place.
- Arrow keys move 1 px (1/96 inch); Shift+arrow moves one ruler division.
- Align Left/Right/etc. align to the edges of the whole selection.
- Backspace deletes as well as Del (Mac keyboards have no Del key).
- Disconnect returns one open symbol for the chain, not the original separate
  pieces: the pieces aren't stored, so later reshaping can't leave them stale.
  (If Draw restored the pieces, this would need piece boundaries in the file.)
- Cutting an open symbol in the middle makes two symbols; cutting a closed one opens
  it at that point and removes its fill.
- Rotate and Slant always work about the selection's centre.
- New text is black when the fill setting is Unfilled (Draw's separate default text
  colour); otherwise it takes the fill setting.
- Text left empty when editing ends is deleted.
- Selecting text loads its font into the text controls.
- Ellipses used as text guides start at 6 o'clock and run clockwise, so centred text
  sits upright across the top, left-justified text climbs the left side, and
  right-justified text comes down the right.
- Fit Text to Curve removes the guide shape (Unfit restores it) rather than keeping
  a visible curve; draw a separate shape if you want the line shown.
- "Paragraph (text margins)" is implemented as a wrap width plus line spacing.
- Blend: an unfilled symbol fades from (or to) a transparent version of the other's
  fill; fills of different kinds blend their main colour as a solid fill; text,
  groups and bitmaps can't be blended (convert text to curves first). Default 10 steps.
- The pattern presets and gradient presets are our own.
- File > Recall is left unimplemented until its meaning is clear (probably "revert
  to the last saved version").

## Notes for the next phases

- **Clipboard keys.** egui normally turns Ctrl+C/X/V (and on Windows Shift+Del,
  Ctrl+Ins, Shift+Ins) into clipboard events before the app sees them. That broke
  the classic Ctrl+V = View Previous, so the app sets eframe's
  `clipboard_shortcuts: false` and maps the keys itself (done in 4a). Cut/Copy use
  an internal clipboard; copying to other programs (as SVG) is a later extra. Phase 5 must give its text-entry fields
  clipboard handling, since egui's text widgets won't get those keys either.
- **Preferences** (handle size, auto scroll, shortcut scheme) reset on each launch;
  saving them belongs with Draw's "Save as default" dialog option (phase 4 or 8).
- Text editing has no clipboard paste or selection of a range of characters yet,
  and input methods for Chinese/Japanese/Korean get only basic support (committed
  text is accepted). Worth adding with 5b.
- librsvg (rsvg-convert, and tools built on it) doesn't support `<textPath>`, so text
  on a curve is missing there; browsers, Inkscape and RGDraw show it.
- `.svgz` (compressed SVG) isn't read yet; it needs a gzip crate.

## Honest risks

- A full clone is many sessions of work, not one. The SVG model and renderer
  (phases 1 and 2) are useful on their own long before the editor is done.
- I can't run the original 16-bit program here, so look-and-behaviour checks
  rely on the help file and the screenshots in it.
- A few details are not in the help file (exact snap behaviour, hit-test sizes,
  default fonts). I'll pick sensible modern behaviour and note each choice (see
  "Decisions" above).
- Until CI runs, Windows and macOS are untested.
