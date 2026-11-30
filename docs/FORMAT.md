# RGDraw SVG format

RGDraw saves ordinary SVG 1.1 (plus `vector-effect`) that browsers, Inkscape,
Illustrator and rsvg display correctly. Settings SVG has no equivalent for are
written as attributes in the `draw:` namespace, which other programs ignore:

    xmlns:draw="urn:drawclone:svg:1"

The namespace is a URN on purpose: it never resolves to a web address. It keeps
the project's original working name (drawclone) so that drawings saved before
the rename to RGDraw keep their settings; it is an identifier, not a display
name, and won't change.

## Units and page

- One SVG user unit is one CSS pixel, 1/96 inch. y points down.
- The root `width`/`height` give the page size in the ruler units (`8.5in`, `21cm`);
  `viewBox="0 0 W H"` gives the same size in px, so coordinates inside are px.
- Angles are degrees, clockwise on screen from 3 o'clock.

Root attributes (all optional when reading):

| Attribute | Meaning | Default |
|---|---|---|
| `draw:version` | Format version, currently `1`. Marks the file as ours: its viewBox is trusted as the page size | |
| `draw:units` | `in` or `cm` (Preferences > Rulers and Grid) | `in` if `width` is in inches, otherwise `cm` |
| `draw:ruler-divisions` | Ruler subdivisions per unit | 8 (in), 10 (cm) |
| `draw:rulers`, `draw:snap`, `draw:grid` | `true`/`false` (`snap` = snap to grid) | true, false, false |
| `draw:grid-spacing` | grid spacing in px | 5 mm (cm) or 1/4 inch |
| `draw:margins` | top right bottom left, px | 48 48 48 48 |
| `draw:reduce-to-fit` | Print option | false |

The palette is stored in `<metadata><draw:palette><draw:color value="#rrggbb"/>…`.
No palette means "use the default palette". `<title>` holds the document title.

## Symbols

| Draw symbol | SVG element | Extra `draw:` attributes |
|---|---|---|
| Line | `<line>` | |
| Rectangle / rounded rectangle | `<rect>` (`rx`/`ry` for rounded) | |
| Ellipse | `<ellipse>` (`<circle>` read as an ellipse) | |
| Polyline / polygon | `<polyline>` / `<polygon>` | |
| Curve | `<path>` | `draw:nodes` (one `s` smooth / `c` cusp per point; a closed subpath's start isn't counted twice), `draw:connected="true"`, `draw:chain="true"` (the first subpath is a chain of open symbols that Connect closed) |
| Pie, arc | `<path>` using `A` arcs | `draw:kind="pie"`/`"arc"`, `draw:cx/cy/rx/ry/start/sweep` |
| Freehand | `<path>` | `draw:kind="freehand"` |
| Text | `<text>` with one `<tspan x y>` per visible line, `xml:space="preserve"` | `draw:line-spacing` (multiple of font size, default 1.2), `draw:wrap-width` (px), `draw:soft="true"` on tspans that continue a wrapped paragraph |
| Text on a curve | `<text>` (no x/y) holding `<textPath xlink:href startOffset>`; the path is in `<defs>`; startOffset 0 / 50% / 100% for left / centre / right | |
| Group | `<g>` | `draw:blend-steps`, `draw:blend-reverse` for blend groups |
| Bitmap | `<image xlink:href>` with `preserveAspectRatio="none"` | |

Every symbol may carry `id`, `draw:name` (Change > Name) and `transform`
(rotate, slant and flip are all kept as one matrix).

## Line and fill

| Setting | SVG | `draw:` extras |
|---|---|---|
| Line colour | `stroke`, `stroke-opacity` | |
| Invisible line | `stroke="none"` | `draw:line-color` keeps the colour |
| Hairline | `stroke-width="1" vector-effect="non-scaling-stroke"` | |
| Width | `stroke-width` (px) | |
| Dash styles | `stroke-dasharray`, scaled to the line width | `draw:dash` = `dash`, `dot`, `dash-dot`, `dash-dot-dot` |
| Cap, join, mitre limit | `stroke-linecap`, `stroke-linejoin`, `stroke-miterlimit` | |
| Line ends | `marker-start`/`marker-end` pointing at generated `<marker>`s | `draw:start`, `draw:end` = `arrow`, `open-arrow`, `circle`, `square` |
| Solid fill | `fill`, `fill-opacity` | |
| Unfilled | `fill="none"` | |
| Even-odd fill | `fill-rule="evenodd"` | |
| Gradient | `fill="url(#…)"` to a `<linearGradient>`/`<radialGradient>` in bounding-box units | |
| Hatch | `fill="url(#…)"` to an 8 px `<pattern>` of lines | `draw:fill="hatch"`, `draw:hatch`, `draw:fill-color` |
| Bitmap pattern | `fill="url(#…)"` to an 8x8 `<pattern>` | `draw:fill="pattern"`, `draw:pattern` (16 hex digits, top row first), `draw:fill-color` |
| Background (behind hatch and pattern) | drawn inside the `<pattern>` when opaque | `draw:background`, `draw:background-opaque` |

Draw's defaults (round caps and joins, mitre limit 10.43 for the 11° rule) differ
from SVG's, so they are always written out; SVG defaults are omitted.

When reading, `draw:` attributes win over the SVG they accompany, so editing a
RGDraw file in another program keeps working as long as the `draw:` attributes
are either kept intact or removed together.

## Reading SVG from other programs

Supported: all basic shapes, paths (full syntax incl. arcs), groups, `<a>`,
`<switch>` (first child), nested `<svg>`, `<use>` of elements and `<symbol>`s,
`viewBox` with `preserveAspectRatio`, transforms, units (px, pt, pc, in, cm, mm, Q,
em, %), presentation attributes, `style` attributes, `<style>` sheets with simple
selectors (`*`, `tag`, `.class`, `#id`, `tag.class`), CSS colours (hex, `rgb()`,
`hsl()`, named), `currentColor`, inherited properties, `opacity` (pushed down onto
group members), `display` and `visibility`, gradients with `href` inheritance,
`gradientUnits="userSpaceOnUse"` and `gradientTransform`, `inkscape:label` as the
symbol name, DOCTYPEs with internal entities.

Not supported, reported as notes after opening: clipping paths, masks, filters,
markers from other programs, pattern fills from other programs (drawn grey),
`<foreignObject>`, spread methods other than pad, CSS at-rules and complex
selectors, `textPath` start offsets other than start, middle or end, images without a size.
Compressed `.svgz` is not supported yet.
