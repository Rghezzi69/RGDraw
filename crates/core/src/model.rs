//! The rgdraw document model.
//!
//! Coordinates are SVG user units, which we fix at CSS pixels: 96 per inch, y pointing
//! down. Angles are in degrees, measured from the positive x axis, positive clockwise
//! on screen (the natural direction in a y-down system, and what SVG arcs use).

use crate::color::Color;
use kurbo::{Affine, BezPath, Point, Rect, Shape, Vec2};

pub const PX_PER_INCH: f64 = 96.0;
pub const PX_PER_CM: f64 = PX_PER_INCH / 2.54;
/// Draw 3: mitre joins sharper than 11 degrees fall back to bevel.
/// SVG expresses this as a mitre limit of 1 / sin(11° / 2).
pub const DRAW_MITER_LIMIT: f64 = 10.43;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Document {
    pub title: Option<String>,
    pub page: Page,
    pub rulers: Rulers,
    /// The document's colour palette; empty means "use the default palette".
    pub palette: Vec<Color>,
    /// Top-level symbols, back to front.
    pub symbols: Vec<Symbol>,
}

impl Document {
    pub fn new() -> Self {
        Self::default()
    }

    /// Visit every symbol depth-first (groups before their children).
    pub fn walk(&self, f: &mut impl FnMut(&Symbol, usize)) {
        fn go(list: &[Symbol], depth: usize, f: &mut impl FnMut(&Symbol, usize)) {
            for s in list {
                f(s, depth);
                if let SymbolKind::Group(g) = &s.kind {
                    go(&g.children, depth + 1, f);
                }
            }
        }
        go(&self.symbols, 0, f);
    }

    pub fn symbol_count(&self) -> usize {
        let mut n = 0;
        self.walk(&mut |_, _| n += 1);
        n
    }

    /// Bounds of everything in page coordinates, or `None` for an empty drawing.
    pub fn content_bounds(&self) -> Option<Rect> {
        self.symbols.iter().filter_map(|s| s.bounds(Affine::IDENTITY)).reduce(|a, b| a.union(b))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Page {
    /// Page width and height in px (1/96 inch).
    pub width: f64,
    pub height: f64,
    pub margins: Margins,
    /// Print option: scale the drawing down to fit the printable area.
    pub reduce_to_fit: bool,
}

impl Default for Page {
    fn default() -> Self {
        // A4 portrait, 1.25 cm margins.
        Page {
            width: 21.0 * PX_PER_CM,
            height: 29.7 * PX_PER_CM,
            margins: Margins::uniform(1.25 * PX_PER_CM),
            reduce_to_fit: false,
        }
    }
}

impl Page {
    pub fn orientation(&self) -> Orientation {
        if self.width > self.height {
            Orientation::Landscape
        } else {
            Orientation::Portrait
        }
    }

    pub fn set_orientation(&mut self, o: Orientation) {
        if o != self.orientation() {
            std::mem::swap(&mut self.width, &mut self.height);
        }
    }

    pub fn rect(&self) -> Rect {
        Rect::new(0.0, 0.0, self.width, self.height)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    Portrait,
    Landscape,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Margins {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

impl Margins {
    pub const fn uniform(v: f64) -> Self {
        Margins { top: v, right: v, bottom: v, left: v }
    }
}

/// Standard page sizes offered by Preferences > Page, in portrait (width, height) px.
pub const PAGE_SIZES: &[(&str, f64, f64)] = &[
    ("Letter", 8.5 * PX_PER_INCH, 11.0 * PX_PER_INCH),
    ("Legal", 8.5 * PX_PER_INCH, 14.0 * PX_PER_INCH),
    ("Tabloid", 11.0 * PX_PER_INCH, 17.0 * PX_PER_INCH),
    ("A5", 14.8 * PX_PER_CM, 21.0 * PX_PER_CM),
    ("A4", 21.0 * PX_PER_CM, 29.7 * PX_PER_CM),
    ("A3", 29.7 * PX_PER_CM, 42.0 * PX_PER_CM),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Units {
    Inches,
    Centimetres,
}

impl Units {
    pub fn px_per_unit(self) -> f64 {
        match self {
            Units::Inches => PX_PER_INCH,
            Units::Centimetres => PX_PER_CM,
        }
    }

    /// Default grid spacing in px: 5 mm, or a quarter inch.
    pub fn default_grid(self) -> f64 {
        match self {
            Units::Inches => 0.25 * PX_PER_INCH,
            Units::Centimetres => 0.5 * PX_PER_CM,
        }
    }

    pub fn suffix(self) -> &'static str {
        match self {
            Units::Inches => "in",
            Units::Centimetres => "cm",
        }
    }
}

/// Preferences > Rulers. Stored in the document so it round-trips.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rulers {
    pub units: Units,
    /// Ruler subdivisions per unit (Draw offers e.g. 8 per inch, 10 per cm).
    pub divisions: u32,
    pub visible: bool,
    /// Snap to grid.
    pub snap: bool,
    /// Show the grid.
    pub grid: bool,
    /// Grid spacing in px.
    pub grid_spacing: f64,
}

impl Default for Rulers {
    fn default() -> Self {
        Rulers {
            units: Units::Centimetres,
            divisions: 10,
            visible: true,
            snap: false,
            grid: false,
            grid_spacing: Units::Centimetres.default_grid(),
        }
    }
}

/// A drawing object. Everything in a drawing is a symbol, including groups.
#[derive(Clone, Debug, PartialEq)]
pub struct Symbol {
    /// SVG `id`, kept so references and other tools' ids survive a round trip.
    pub id: Option<String>,
    /// Change > Name.
    pub name: Option<String>,
    /// Rotation, slant and flip, applied to the geometry in `kind`.
    pub transform: Affine,
    pub style: Style,
    pub kind: SymbolKind,
}

impl Symbol {
    pub fn new(kind: SymbolKind) -> Self {
        Symbol { id: None, name: None, transform: Affine::IDENTITY, style: Style::default(), kind }
    }

    pub fn with_style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    pub fn with_transform(mut self, t: Affine) -> Self {
        self.transform = t;
        self
    }

    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Bounds after applying `parent * self.transform`, including children of groups.
    /// Strokes are not included. Text bounds are estimated (no font metrics yet).
    pub fn bounds(&self, parent: Affine) -> Option<Rect> {
        let t = parent * self.transform;
        match &self.kind {
            SymbolKind::Group(g) => g.children.iter().filter_map(|c| c.bounds(t)).reduce(|a, b| a.union(b)),
            SymbolKind::Text(text) => Some(t.transform_rect_bbox(text.bounds())),
            _ => self.kind.outline().map(|p| (t * p).bounding_box()),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SymbolKind {
    Line {
        p0: Point,
        p1: Point,
    },
    /// Rectangle; non-zero radii make it a rounded rectangle.
    Rect {
        rect: Rect,
        rx: f64,
        ry: f64,
    },
    Ellipse {
        center: Point,
        rx: f64,
        ry: f64,
    },
    Polyline {
        points: Vec<Point>,
        closed: bool,
    },
    Curve(Curve),
    /// Pie (closed wedge) or open arc of an ellipse.
    Pie(EllipticArc),
    Arc(EllipticArc),
    /// Freehand stroke, already smoothed to a Bezier path.
    Freehand {
        path: BezPath,
    },
    Text(Text),
    Group(Group),
    Bitmap(Bitmap),
}

impl SymbolKind {
    pub fn kind_name(&self) -> &'static str {
        match self {
            SymbolKind::Line { .. } => "Line",
            SymbolKind::Rect { rx, ry, .. } if *rx > 0.0 || *ry > 0.0 => "Rounded rectangle",
            SymbolKind::Rect { .. } => "Rectangle",
            SymbolKind::Ellipse { .. } => "Ellipse",
            SymbolKind::Polyline { closed: true, .. } => "Polygon",
            SymbolKind::Polyline { .. } => "Polyline",
            SymbolKind::Curve(_) => "Curve",
            SymbolKind::Pie(_) => "Pie",
            SymbolKind::Arc(_) => "Arc",
            SymbolKind::Freehand { .. } => "Freehand",
            SymbolKind::Text(_) => "Text",
            SymbolKind::Group(_) => "Group",
            SymbolKind::Bitmap(_) => "Bitmap",
        }
    }

    /// Whether the symbol's outline is closed, i.e. can take a fill.
    pub fn is_closed(&self) -> bool {
        match self {
            SymbolKind::Line { .. } | SymbolKind::Arc(_) | SymbolKind::Freehand { .. } => false,
            SymbolKind::Polyline { closed, .. } => *closed,
            SymbolKind::Curve(c) => c.connected || path_is_closed(&c.path),
            _ => true,
        }
    }

    /// Geometry as a Bezier path in the symbol's local coordinates.
    /// `None` for groups and text (text outlines need fonts: phase 5).
    pub fn outline(&self) -> Option<BezPath> {
        const TOL: f64 = 0.05;
        Some(match self {
            SymbolKind::Line { p0, p1 } => {
                let mut p = BezPath::new();
                p.move_to(*p0);
                p.line_to(*p1);
                p
            }
            SymbolKind::Rect { rect, rx, ry } => {
                if *rx > 0.0 || *ry > 0.0 {
                    rounded_rect_path(*rect, *rx, *ry)
                } else {
                    rect.to_path(TOL)
                }
            }
            SymbolKind::Ellipse { center, rx, ry } => {
                let mut p = kurbo::Ellipse::new(*center, Vec2::new(*rx, *ry), 0.0).to_path(TOL);
                // kurbo leaves the ellipse's path open; it is a closed shape.
                if !path_is_closed(&p) {
                    p.close_path();
                }
                p
            }
            SymbolKind::Polyline { points, closed } => {
                let mut p = BezPath::new();
                for (i, pt) in points.iter().enumerate() {
                    if i == 0 {
                        p.move_to(*pt);
                    } else {
                        p.line_to(*pt);
                    }
                }
                if *closed && !points.is_empty() {
                    p.close_path();
                }
                p
            }
            SymbolKind::Curve(c) => c.path.clone(),
            SymbolKind::Freehand { path } => path.clone(),
            SymbolKind::Pie(a) => {
                let mut p = BezPath::new();
                p.move_to(a.center);
                p.line_to(a.start_point());
                p.extend(a.kurbo_arc().append_iter(TOL));
                p.close_path();
                p
            }
            SymbolKind::Arc(a) => {
                let mut p = BezPath::new();
                p.move_to(a.start_point());
                p.extend(a.kurbo_arc().append_iter(TOL));
                p
            }
            SymbolKind::Bitmap(b) => b.rect.to_path(TOL),
            SymbolKind::Text(_) | SymbolKind::Group(_) => return None,
        })
    }
}

fn path_is_closed(p: &BezPath) -> bool {
    matches!(p.elements().last(), Some(kurbo::PathEl::ClosePath))
}

/// Rounded rectangle with independent x and y radii (kurbo's RoundedRect is circular).
pub fn rounded_rect_path(r: Rect, rx: f64, ry: f64) -> BezPath {
    let r = r.abs();
    let rx = rx.min(r.width() / 2.0).max(0.0);
    let ry = ry.min(r.height() / 2.0).max(0.0);
    const K: f64 = 0.552_284_749_830_793_6; // 4/3 (sqrt 2 - 1)
    let (kx, ky) = (rx * K, ry * K);
    let mut p = BezPath::new();
    p.move_to((r.x0 + rx, r.y0));
    p.line_to((r.x1 - rx, r.y0));
    p.curve_to((r.x1 - rx + kx, r.y0), (r.x1, r.y0 + ry - ky), (r.x1, r.y0 + ry));
    p.line_to((r.x1, r.y1 - ry));
    p.curve_to((r.x1, r.y1 - ry + ky), (r.x1 - rx + kx, r.y1), (r.x1 - rx, r.y1));
    p.line_to((r.x0 + rx, r.y1));
    p.curve_to((r.x0 + rx - kx, r.y1), (r.x0, r.y1 - ry + ky), (r.x0, r.y1 - ry));
    p.line_to((r.x0, r.y0 + ry));
    p.curve_to((r.x0, r.y0 + ry - ky), (r.x0 + rx - kx, r.y0), (r.x0 + rx, r.y0));
    p.close_path();
    p
}

/// Curve symbol: a Bezier path. A connected symbol (Change > Arrange > Connect) is a
/// curve made by joining symbols; Disconnect splits it again.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Curve {
    pub path: BezPath,
    /// Smooth or cusp flag for each point in path order. The closing point of a closed
    /// subpath that repeats its start is not counted again (see `reshape::NodePath`).
    /// May be empty when unknown (e.g. a path from another program); editors then
    /// infer it from the tangents.
    pub nodes: Vec<NodeKind>,
    pub connected: bool,
    /// For connected symbols: the first subpath is a chain of open symbols that
    /// Connect closed. Disconnect opens it again; other subpaths were closed shapes.
    pub chain: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Smooth,
    Cusp,
}

/// Part of an ellipse: a pie wedge or an open arc.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EllipticArc {
    pub center: Point,
    pub rx: f64,
    pub ry: f64,
    /// Degrees, clockwise on screen from 3 o'clock.
    pub start_angle: f64,
    /// Degrees; positive is clockwise on screen. |sweep| <= 360.
    pub sweep_angle: f64,
}

impl EllipticArc {
    pub fn point_at(&self, deg: f64) -> Point {
        let a = deg.to_radians();
        Point::new(self.center.x + self.rx * a.cos(), self.center.y + self.ry * a.sin())
    }
    pub fn start_point(&self) -> Point {
        self.point_at(self.start_angle)
    }
    pub fn end_point(&self) -> Point {
        self.point_at(self.start_angle + self.sweep_angle)
    }
    pub fn kurbo_arc(&self) -> kurbo::Arc {
        kurbo::Arc::new(
            self.center,
            Vec2::new(self.rx, self.ry),
            self.start_angle.to_radians(),
            self.sweep_angle.to_radians(),
            0.0,
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    /// Baseline origin of the first line (left end for left-justified text,
    /// centre for centred, right end for right-justified).
    pub origin: Point,
    pub lines: Vec<String>,
    pub font: Font,
    pub align: TextAlign,
    /// Baseline-to-baseline distance as a multiple of the font size.
    pub line_spacing: f64,
    /// Change > Paragraph: lines wrap at word boundaries to this width (px). The
    /// paragraph box spans `origin.x` to `origin.x + width` for left-justified text,
    /// is centred on `origin.x` for centred text, and ends there for right-justified.
    pub wrap_width: Option<f64>,
    /// Change > Fit Text to Curve: the text runs along this path (local
    /// coordinates), all lines joined by spaces. Justification places it at the
    /// start, middle or end of the path. `origin` is then unused.
    pub path: Option<BezPath>,
}

impl Text {
    pub fn new(origin: Point, content: &str) -> Self {
        Text {
            origin,
            lines: content.split('\n').map(str::to_owned).collect(),
            font: Font::default(),
            align: TextAlign::Left,
            line_spacing: 1.2,
            wrap_width: None,
            path: None,
        }
    }

    /// The lines as they appear on the page after wrapping: (paragraph index, text).
    /// Uses the installed text engine; without one, paragraphs aren't wrapped.
    pub fn visual_lines(&self) -> Vec<VisualLine> {
        match TEXT_ENGINE.get().and_then(|e| (e.lines)(self)) {
            Some(l) => l,
            None => self.lines.iter().cloned().enumerate().collect(),
        }
    }

    /// The text as one run, as it is laid along a path.
    pub fn joined(&self) -> String {
        self.lines.join(" ")
    }

    pub fn line_height(&self) -> f64 {
        self.font.size * self.line_spacing
    }

    /// Layout bounds (from the first line's ascent to the last line's descent, across
    /// the widest line), measured with real fonts when a text engine is installed
    /// (see [`set_text_engine`]), otherwise estimated.
    pub fn bounds(&self) -> Rect {
        match TEXT_ENGINE.get().and_then(|e| (e.measure)(self)) {
            Some(r) => r,
            None => self.estimated_bounds(),
        }
    }

    /// Text normally has no outline; the line style only applies when someone set a
    /// visible, non-default one (see the SVG writer).
    pub fn outlined(style: &Style) -> bool {
        style.line.visible && style.line != LineStyle::default()
    }

    /// Rough bounds from character counts, used when no text engine is installed.
    pub fn estimated_bounds(&self) -> Rect {
        if let Some(p) = &self.path {
            return p.bounding_box().inflate(self.font.size, self.font.size);
        }
        let longest = self.lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as f64;
        let w = longest * self.font.size * 0.55;
        let x0 = match self.align {
            TextAlign::Left => self.origin.x,
            TextAlign::Center => self.origin.x - w / 2.0,
            TextAlign::Right => self.origin.x - w,
        };
        let top = self.origin.y - self.font.size * 0.8;
        let n = self.lines.len().max(1) as f64;
        let bottom = self.origin.y + (n - 1.0) * self.line_height() + self.font.size * 0.25;
        Rect::new(x0, top, x0 + w, bottom)
    }
}

/// Hooks into a text engine with real fonts. The model has no font code of its
/// own; the renderer installs one so selection, hit testing and the SVG writer's
/// line wrapping match what is drawn.
#[derive(Clone, Copy)]
pub struct TextEngine {
    /// Layout bounds in the text's local coordinates.
    pub measure: fn(&Text) -> Option<Rect>,
    /// Lines after wrapping: (paragraph index, text).
    pub lines: fn(&Text) -> Option<Vec<VisualLine>>,
}

/// A line after wrapping: (paragraph index, text).
pub type VisualLine = (usize, String);

static TEXT_ENGINE: std::sync::OnceLock<TextEngine> = std::sync::OnceLock::new();

/// Install the text engine hooks (first call wins).
pub fn set_text_engine(e: TextEngine) {
    let _ = TEXT_ENGINE.set(e);
}

#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    pub family: String,
    /// Size in px (1 pt = 4/3 px).
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

impl Default for Font {
    fn default() -> Self {
        // Draw's default typeface isn't documented; we pick a widely available sans
        // at 12 pt.
        Font { family: "sans-serif".into(), size: 16.0, bold: false, italic: false, underline: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Group {
    pub children: Vec<Symbol>,
    /// Set when the group was produced by Change > Blend.
    pub blend: Option<Blend>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blend {
    /// 1 to 100 intermediate steps.
    pub steps: u32,
    pub reverse_points: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bitmap {
    /// Where the image is placed, in local coordinates.
    pub rect: Rect,
    /// `data:` URI or a path/URL relative to the document.
    pub href: String,
}

/// Line and fill attributes of a symbol (the Color tool settings).
#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    pub line: LineStyle,
    pub fill: Fill,
    pub fill_rule: FillRule,
    /// Background behind hatch and bitmap-pattern fills.
    pub background: Background,
}

impl Default for Style {
    /// Draw 3's documented defaults.
    fn default() -> Self {
        Style {
            line: LineStyle::default(),
            fill: Fill::None,
            fill_rule: FillRule::NonZero,
            background: Background { color: Color::WHITE, opaque: false },
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LineStyle {
    /// `false` is Draw's "invisible" line; the colour is kept.
    pub visible: bool,
    pub color: Color,
    pub width: LineWidth,
    pub dash: Dash,
    pub cap: LineCap,
    pub join: LineJoin,
    pub miter_limit: f64,
    pub start: LineEnd,
    pub end: LineEnd,
}

impl Default for LineStyle {
    fn default() -> Self {
        LineStyle {
            visible: true,
            color: Color::BLACK,
            width: LineWidth::Hairline,
            dash: Dash::Solid,
            cap: LineCap::Round,
            join: LineJoin::Round,
            miter_limit: DRAW_MITER_LIMIT,
            start: LineEnd::None,
            end: LineEnd::None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LineWidth {
    /// Thinnest line the output device can draw, whatever the zoom.
    Hairline,
    /// Width in px.
    Width(f64),
}

impl LineWidth {
    /// Width used for dash and arrow sizing (a hairline counts as 1).
    pub fn nominal(self) -> f64 {
        match self {
            LineWidth::Hairline => 1.0,
            LineWidth::Width(w) => w,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Dash {
    Solid,
    Dash,
    Dot,
    DashDot,
    DashDotDot,
    /// Explicit dash array in px, as read from other SVG files.
    Custom(Vec<f64>),
}

impl Dash {
    pub fn keyword(&self) -> Option<&'static str> {
        Some(match self {
            Dash::Solid => "solid",
            Dash::Dash => "dash",
            Dash::Dot => "dot",
            Dash::DashDot => "dash-dot",
            Dash::DashDotDot => "dash-dot-dot",
            Dash::Custom(_) => return None,
        })
    }

    pub fn from_keyword(s: &str) -> Option<Dash> {
        Some(match s {
            "solid" => Dash::Solid,
            "dash" => Dash::Dash,
            "dot" => Dash::Dot,
            "dash-dot" => Dash::DashDot,
            "dash-dot-dot" => Dash::DashDotDot,
            _ => return None,
        })
    }

    /// Dash array in px for a line of width `w` (patterns scale with the width,
    /// with a minimum so hairlines stay legible).
    pub fn array(&self, w: f64) -> Option<Vec<f64>> {
        let u = w.max(1.0);
        let v = |a: &[f64]| Some(a.iter().map(|x| x * u).collect());
        match self {
            Dash::Solid => None,
            Dash::Dash => v(&[6.0, 3.0]),
            Dash::Dot => v(&[1.0, 2.0]),
            Dash::DashDot => v(&[6.0, 2.0, 1.0, 2.0]),
            Dash::DashDotDot => v(&[6.0, 2.0, 1.0, 2.0, 1.0, 2.0]),
            Dash::Custom(a) => Some(a.clone()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineCap {
    Round,
    Square,
    Flat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineJoin {
    Round,
    Miter,
    Bevel,
}

/// Line end decoration. The help file doesn't list Draw's exact set; this is ours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnd {
    None,
    Arrow,
    OpenArrow,
    Circle,
    Square,
}

impl LineEnd {
    pub const ALL: [LineEnd; 5] = [LineEnd::None, LineEnd::Arrow, LineEnd::OpenArrow, LineEnd::Circle, LineEnd::Square];

    pub fn keyword(self) -> &'static str {
        match self {
            LineEnd::None => "none",
            LineEnd::Arrow => "arrow",
            LineEnd::OpenArrow => "open-arrow",
            LineEnd::Circle => "circle",
            LineEnd::Square => "square",
        }
    }

    pub fn from_keyword(s: &str) -> Option<LineEnd> {
        LineEnd::ALL.into_iter().find(|e| e.keyword() == s)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fill {
    None,
    Solid(Color),
    Hatch {
        style: HatchStyle,
        color: Color,
    },
    /// 8x8 one-bit pattern, top row first, most significant bit on the left.
    Pattern {
        bits: [u8; 8],
        color: Color,
    },
    Gradient(Gradient),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HatchStyle {
    Horizontal,
    Vertical,
    ForwardDiagonal,
    BackwardDiagonal,
    Cross,
    DiagonalCross,
}

impl HatchStyle {
    pub const ALL: [HatchStyle; 6] = [
        HatchStyle::Horizontal,
        HatchStyle::Vertical,
        HatchStyle::ForwardDiagonal,
        HatchStyle::BackwardDiagonal,
        HatchStyle::Cross,
        HatchStyle::DiagonalCross,
    ];

    pub fn keyword(self) -> &'static str {
        match self {
            HatchStyle::Horizontal => "horizontal",
            HatchStyle::Vertical => "vertical",
            HatchStyle::ForwardDiagonal => "forward-diagonal",
            HatchStyle::BackwardDiagonal => "backward-diagonal",
            HatchStyle::Cross => "cross",
            HatchStyle::DiagonalCross => "diagonal-cross",
        }
    }

    pub fn from_keyword(s: &str) -> Option<HatchStyle> {
        HatchStyle::ALL.into_iter().find(|h| h.keyword() == s)
    }

    /// Size of one hatch tile in px.
    pub const TILE: f64 = 8.0;

    /// Line segments of one tile (in a TILE x TILE box) for this hatch.
    pub fn tile_segments(self) -> Vec<(Point, Point)> {
        let t = Self::TILE;
        // Centred on a pixel row/column so 1 px lines are crisp at 100%.
        let h = t / 2.0 - 0.5;
        let horiz = vec![(Point::new(0.0, h), Point::new(t, h))];
        let vert = vec![(Point::new(h, 0.0), Point::new(h, t))];
        // Diagonals overshoot the corners so tiles join without gaps.
        let fwd = vec![
            (Point::new(-1.0, t + 1.0), Point::new(t + 1.0, -1.0)),
            (Point::new(-1.0, 1.0), Point::new(1.0, -1.0)),
            (Point::new(t - 1.0, t + 1.0), Point::new(t + 1.0, t - 1.0)),
        ];
        let back = vec![
            (Point::new(-1.0, -1.0), Point::new(t + 1.0, t + 1.0)),
            (Point::new(t - 1.0, -1.0), Point::new(t + 1.0, 1.0)),
            (Point::new(-1.0, t - 1.0), Point::new(1.0, t + 1.0)),
        ];
        match self {
            HatchStyle::Horizontal => horiz,
            HatchStyle::Vertical => vert,
            HatchStyle::ForwardDiagonal => fwd,
            HatchStyle::BackwardDiagonal => back,
            HatchStyle::Cross => [horiz, vert].concat(),
            HatchStyle::DiagonalCross => [fwd, back].concat(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    pub kind: GradientKind,
    /// (offset 0..=1, colour), sorted by offset.
    pub stops: Vec<(f64, Color)>,
}

impl Gradient {
    pub fn linear(angle_deg: f64, from: Color, to: Color) -> Self {
        let a = angle_deg.to_radians();
        let d = Vec2::new(a.cos(), a.sin()) * 0.5;
        let c = Point::new(0.5, 0.5);
        Gradient { kind: GradientKind::Linear { start: c - d, end: c + d }, stops: vec![(0.0, from), (1.0, to)] }
    }
}

/// Gradient geometry in object-bounding-box units: (0,0) is the top left of the
/// symbol's bounds and (1,1) the bottom right.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GradientKind {
    Linear { start: Point, end: Point },
    Radial { center: Point, radius: f64, focus: Point },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillRule {
    NonZero,
    EvenOdd,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Background {
    pub color: Color,
    /// Transparent backgrounds let what's underneath show between hatch lines.
    pub opaque: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pie_outline_closes_at_centre() {
        let a = EllipticArc { center: Point::new(10.0, 10.0), rx: 5.0, ry: 5.0, start_angle: 0.0, sweep_angle: 90.0 };
        let p = SymbolKind::Pie(a).outline().unwrap();
        let bb = p.bounding_box();
        assert!((bb.x0 - 10.0).abs() < 1e-9 && (bb.y0 - 10.0).abs() < 1e-9);
        assert!((bb.x1 - 15.0).abs() < 1e-6 && (bb.y1 - 15.0).abs() < 1e-6);
        assert!((a.end_point() - Point::new(10.0, 15.0)).hypot() < 1e-9);
    }

    #[test]
    fn closed_kinds_have_closed_outlines() {
        let kinds = [
            SymbolKind::Ellipse { center: Point::ORIGIN, rx: 5.0, ry: 3.0 },
            SymbolKind::Rect { rect: Rect::new(0.0, 0.0, 5.0, 5.0), rx: 0.0, ry: 0.0 },
            SymbolKind::Rect { rect: Rect::new(0.0, 0.0, 5.0, 5.0), rx: 1.0, ry: 1.0 },
        ];
        for k in kinds {
            assert!(path_is_closed(&k.outline().unwrap()), "{}", k.kind_name());
        }
    }

    #[test]
    fn group_bounds_include_transform() {
        let r = Symbol::new(SymbolKind::Rect { rect: Rect::new(0.0, 0.0, 10.0, 10.0), rx: 0.0, ry: 0.0 });
        let g = Symbol::new(SymbolKind::Group(Group { children: vec![r], blend: None }))
            .with_transform(Affine::translate((100.0, 50.0)));
        assert_eq!(g.bounds(Affine::IDENTITY), Some(Rect::new(100.0, 50.0, 110.0, 60.0)));
    }

    #[test]
    fn page_orientation_swaps() {
        let mut p = Page::default(); // A4
        p.set_orientation(Orientation::Landscape);
        assert!((p.width - 29.7 * PX_PER_CM).abs() < 1e-9 && (p.height - 21.0 * PX_PER_CM).abs() < 1e-9);
    }
}
