//! Preview renderer: draws a rgdraw [`Document`] into a tiny-skia pixmap.
//!
//! Covers every symbol kind, including text (via [`text`], which uses the fonts
//! installed on the system).

use rgdraw_core::kurbo::{self, Affine, BezPath, PathEl, Point, Shape, Vec2};
use rgdraw_core::model::*;
use rgdraw_core::{Color, Document};
use std::path::{Path, PathBuf};
pub mod export;
pub mod import;
pub mod print;
pub mod text;

use tiny_skia as sk;
pub use tiny_skia;

#[derive(Clone, Debug, Default)]
pub struct RenderOptions {
    /// Directory used to resolve relative bitmap paths.
    pub base_dir: Option<PathBuf>,
}

/// Draw every symbol of `doc` onto `pixmap`. `view` maps page px to pixmap pixels.
/// The page background is not painted; callers decide what goes underneath.
pub fn render(doc: &Document, pixmap: &mut sk::PixmapMut, view: Affine, opts: &RenderOptions) {
    text::install();
    let mut r = Renderer { pixmap, opts };
    for s in &doc.symbols {
        r.symbol(s, view);
    }
}

/// Render the whole page at `scale` device pixels per px onto white, as PNG bytes.
pub fn render_page_png(doc: &Document, scale: f64, opts: &RenderOptions) -> Result<Vec<u8>, String> {
    let w = (doc.page.width * scale).ceil().max(1.0) as u32;
    let h = (doc.page.height * scale).ceil().max(1.0) as u32;
    let mut pm = sk::Pixmap::new(w, h).ok_or("page too large to render")?;
    pm.fill(sk::Color::WHITE);
    render(doc, &mut pm.as_mut(), Affine::scale(scale), opts);
    pm.encode_png().map_err(|e| e.to_string())
}

struct Renderer<'p, 'a, 'o> {
    pixmap: &'p mut sk::PixmapMut<'a>,
    opts: &'o RenderOptions,
}

fn ts(a: Affine) -> sk::Transform {
    let c = a.as_coeffs();
    sk::Transform::from_row(c[0] as f32, c[1] as f32, c[2] as f32, c[3] as f32, c[4] as f32, c[5] as f32)
}

fn sk_color(c: Color) -> sk::Color {
    sk::Color::from_rgba8(c.r, c.g, c.b, c.a)
}

pub fn to_sk_path(p: &BezPath) -> Option<sk::Path> {
    let mut b = sk::PathBuilder::new();
    for el in p.elements() {
        match *el {
            PathEl::MoveTo(p) => b.move_to(p.x as f32, p.y as f32),
            PathEl::LineTo(p) => b.line_to(p.x as f32, p.y as f32),
            PathEl::QuadTo(a, p) => b.quad_to(a.x as f32, a.y as f32, p.x as f32, p.y as f32),
            PathEl::CurveTo(a, c, p) => {
                b.cubic_to(a.x as f32, a.y as f32, c.x as f32, c.y as f32, p.x as f32, p.y as f32)
            }
            PathEl::ClosePath => b.close(),
        }
    }
    b.finish()
}

/// Uniform scale factor of an affine (geometric mean of the axis scales).
fn scale_of(a: Affine) -> f64 {
    a.determinant().abs().sqrt()
}

impl Renderer<'_, '_, '_> {
    fn symbol(&mut self, s: &Symbol, parent: Affine) {
        let t = parent * s.transform;
        match &s.kind {
            SymbolKind::Group(g) => {
                for c in &g.children {
                    self.symbol(c, t);
                }
            }
            SymbolKind::Text(tx) => self.text(tx, &s.style, t),
            SymbolKind::Bitmap(b) => self.bitmap(b, t),
            kind => {
                let Some(outline) = kind.outline() else { return };
                let Some(path) = to_sk_path(&outline) else { return };
                if !matches!(kind, SymbolKind::Line { .. }) {
                    self.fill(&path, &outline, &s.style, t);
                }
                if s.style.line.visible {
                    self.stroke(&path, &outline, &s.style.line, t);
                }
            }
        }
    }

    fn text(&mut self, tx: &Text, style: &Style, t: Affine) {
        let lay = text::layout(tx);
        let Some(path) = to_sk_path(&lay.outline) else { return };
        // Glyphs always fill non-zero, whatever the symbol's fill rule says.
        let st = Style { fill_rule: FillRule::NonZero, ..style.clone() };
        self.fill(&path, &lay.outline, &st, t);
        if lay.synthetic_bold {
            // No bold face installed: thicken the letters with their own colour.
            if let Some(c) = text_color(&st.fill) {
                let mut paint = sk::Paint::default();
                paint.set_color(sk_color(c));
                let s = sk::Stroke {
                    width: (tx.font.size * 0.035) as f32,
                    line_join: sk::LineJoin::Round,
                    ..Default::default()
                };
                self.pixmap.stroke_path(&path, &paint, &s, ts(t), None);
            }
        }
        if Text::outlined(style) {
            self.stroke(&path, &lay.outline, &style.line, t);
        }
    }

    fn fill(&mut self, path: &sk::Path, outline: &BezPath, st: &Style, t: Affine) {
        let rule = match st.fill_rule {
            FillRule::NonZero => sk::FillRule::Winding,
            FillRule::EvenOdd => sk::FillRule::EvenOdd,
        };
        let mut paint = sk::Paint::default();
        match &st.fill {
            Fill::None => {}
            Fill::Solid(c) => {
                paint.set_color(sk_color(*c));
                self.pixmap.fill_path(path, &paint, rule, ts(t), None);
            }
            Fill::Gradient(g) => {
                let bb = outline.bounding_box();
                if bb.width() <= 0.0 || bb.height() <= 0.0 {
                    return;
                }
                let bbox = Affine::new([bb.width(), 0.0, 0.0, bb.height(), bb.x0, bb.y0]);
                let stops: Vec<sk::GradientStop> =
                    g.stops.iter().map(|(o, c)| sk::GradientStop::new(*o as f32, sk_color(*c))).collect();
                // tiny-skia applies the path transform to shaders too, so shader
                // transforms are in the symbol's local space.
                let st = ts(bbox);
                let p = |p: Point| sk::Point::from_xy(p.x as f32, p.y as f32);
                let shader = match g.kind {
                    GradientKind::Linear { start, end } => {
                        sk::LinearGradient::new(p(start), p(end), stops, sk::SpreadMode::Pad, st)
                    }
                    GradientKind::Radial { center, radius, focus } => {
                        sk::RadialGradient::new(p(focus), 0.0, p(center), radius as f32, stops, sk::SpreadMode::Pad, st)
                    }
                };
                if let Some(shader) = shader {
                    paint.shader = shader;
                    self.pixmap.fill_path(path, &paint, rule, ts(t), None);
                }
            }
            Fill::Hatch { .. } | Fill::Pattern { .. } => {
                // Draw the tile at device resolution so lines stay crisp when zoomed.
                let k = scale_of(t).clamp(0.25, 32.0);
                let Some(tile) = pattern_tile(&st.fill, st.background, k) else { return };
                paint.shader = sk::Pattern::new(
                    tile.as_ref(),
                    sk::SpreadMode::Repeat,
                    sk::FilterQuality::Bilinear,
                    1.0,
                    ts(Affine::scale(1.0 / k)),
                );
                self.pixmap.fill_path(path, &paint, rule, ts(t), None);
            }
        }
    }

    fn stroke(&mut self, path: &sk::Path, outline: &BezPath, l: &LineStyle, t: Affine) {
        let mut paint = sk::Paint::default();
        paint.set_color(sk_color(l.color));
        let width = match l.width {
            LineWidth::Hairline => 0.0,
            LineWidth::Width(w) => w,
        };
        let stroke = sk::Stroke {
            width: width as f32,
            miter_limit: l.miter_limit as f32,
            line_cap: match l.cap {
                LineCap::Round => sk::LineCap::Round,
                LineCap::Square => sk::LineCap::Square,
                LineCap::Flat => sk::LineCap::Butt,
            },
            line_join: match l.join {
                LineJoin::Round => sk::LineJoin::Round,
                LineJoin::Miter => sk::LineJoin::Miter,
                LineJoin::Bevel => sk::LineJoin::Bevel,
            },
            dash: l
                .dash
                .array(l.width.nominal())
                .and_then(|a| sk::StrokeDash::new(a.into_iter().map(|v| v as f32).collect(), 0.0)),
        };
        self.pixmap.stroke_path(path, &paint, &stroke, ts(t), None);

        // Line ends, matching the SVG markers the writer emits.
        if l.start != LineEnd::None || l.end != LineEnd::None {
            let size = 4.0 * l.width.nominal();
            if let Some((p, dir)) = end_tangent(outline, false) {
                self.line_end(l.end, false, p, dir, size, l.color, t);
            }
            if let Some((p, dir)) = end_tangent(outline, true) {
                self.line_end(l.start, true, p, dir, size, l.color, t);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn line_end(&mut self, end: LineEnd, is_start: bool, at: Point, dir: Vec2, size: f64, c: Color, t: Affine) {
        // Same 10x10 shapes and reference points as the writer's <marker>s.
        let k = size / 10.0;
        let (pts, ref_x, closed): (&[(f64, f64)], f64, bool) = match (end, is_start) {
            (LineEnd::None, _) => return,
            (LineEnd::Arrow, false) => (&[(0.0, 0.0), (10.0, 5.0), (0.0, 10.0)], 9.0, true),
            (LineEnd::Arrow, true) => (&[(10.0, 0.0), (0.0, 5.0), (10.0, 10.0)], 1.0, true),
            (LineEnd::OpenArrow, false) => (&[(1.0, 1.0), (9.0, 5.0), (1.0, 9.0)], 9.0, false),
            (LineEnd::OpenArrow, true) => (&[(9.0, 1.0), (1.0, 5.0), (9.0, 9.0)], 1.0, false),
            (LineEnd::Circle, _) => (&[], 5.0, true),
            (LineEnd::Square, _) => (&[(1.0, 1.0), (9.0, 1.0), (9.0, 9.0), (1.0, 9.0)], 5.0, true),
        };
        let frame = t
            * Affine::translate(at.to_vec2())
            * Affine::rotate(dir.atan2())
            * Affine::scale(k)
            * Affine::translate((-ref_x, -5.0));
        let mut bp = BezPath::new();
        if end == LineEnd::Circle {
            bp = kurbo::Circle::new((5.0, 5.0), 4.0).to_path(0.01);
        } else {
            for (i, (x, y)) in pts.iter().enumerate() {
                if i == 0 {
                    bp.move_to((*x, *y));
                } else {
                    bp.line_to((*x, *y));
                }
            }
            if closed {
                bp.close_path();
            }
        }
        let Some(path) = to_sk_path(&bp) else { return };
        let mut paint = sk::Paint::default();
        paint.set_color(sk_color(c));
        if closed {
            self.pixmap.fill_path(&path, &paint, sk::FillRule::Winding, ts(frame), None);
        } else {
            let s = sk::Stroke { width: 1.5, ..Default::default() };
            self.pixmap.stroke_path(&path, &paint, &s, ts(frame), None);
        }
    }

    fn bitmap(&mut self, b: &Bitmap, t: Affine) {
        let r = b.rect;
        match load_image(&b.href, self.opts.base_dir.as_deref()) {
            Some(img) => {
                let m = t
                    * Affine::translate((r.x0, r.y0))
                    * Affine::scale_non_uniform(r.width() / img.width() as f64, r.height() / img.height() as f64);
                let paint = sk::Paint {
                    shader: sk::Pattern::new(
                        img.as_ref(),
                        sk::SpreadMode::Pad,
                        sk::FilterQuality::Bilinear,
                        1.0,
                        sk::Transform::identity(),
                    ),
                    ..Default::default()
                };
                let rect = sk::Rect::from_xywh(0.0, 0.0, img.width() as f32, img.height() as f32).unwrap();
                self.pixmap.fill_rect(rect, &paint, ts(m), None);
            }
            None => {
                // Placeholder: grey box with a cross.
                let Some(path) = to_sk_path(&r.to_path(0.1)) else { return };
                let mut paint = sk::Paint::default();
                paint.set_color_rgba8(220, 220, 220, 255);
                self.pixmap.fill_path(&path, &paint, sk::FillRule::Winding, ts(t), None);
                let mut x = BezPath::new();
                x.move_to((r.x0, r.y0));
                x.line_to((r.x1, r.y1));
                x.move_to((r.x1, r.y0));
                x.line_to((r.x0, r.y1));
                paint.set_color_rgba8(140, 140, 140, 255);
                let s = sk::Stroke { width: 0.0, ..Default::default() };
                if let Some(xp) = to_sk_path(&x) {
                    self.pixmap.stroke_path(&xp, &paint, &s, ts(t), None);
                }
                self.pixmap.stroke_path(&path, &paint, &s, ts(t), None);
            }
        }
    }
}

fn text_color(f: &Fill) -> Option<Color> {
    match f {
        Fill::None => None,
        Fill::Solid(c) => Some(*c),
        Fill::Hatch { color, .. } | Fill::Pattern { color, .. } => Some(*color),
        Fill::Gradient(g) => g.stops.first().map(|s| s.1),
    }
}

/// A hatch or bit-pattern tile, `k` device pixels per px.
fn pattern_tile(fill: &Fill, bg: Background, k: f64) -> Option<sk::Pixmap> {
    let size = (8.0 * k).round().max(1.0) as u32;
    let k = size as f64 / 8.0;
    let mut tile = sk::Pixmap::new(size, size)?;
    if bg.opaque {
        tile.fill(sk_color(bg.color));
    }
    let mut paint = sk::Paint::default();
    let scale = ts(Affine::scale(k));
    match fill {
        Fill::Hatch { style, color } => {
            paint.set_color(sk_color(*color));
            let mut p = BezPath::new();
            for (a, b) in style.tile_segments() {
                p.move_to(a);
                p.line_to(b);
            }
            let s = sk::Stroke { width: 1.0, ..Default::default() };
            tile.stroke_path(&to_sk_path(&p)?, &paint, &s, scale, None);
        }
        Fill::Pattern { bits, color } => {
            paint.set_color(sk_color(*color));
            paint.anti_alias = false;
            for (y, row) in bits.iter().enumerate() {
                for x in 0..8 {
                    if row & (0x80 >> x) != 0 {
                        let r = sk::Rect::from_xywh(x as f32, y as f32, 1.0, 1.0)?;
                        tile.fill_rect(r, &paint, scale, None);
                    }
                }
            }
        }
        _ => return None,
    }
    Some(tile)
}

/// Point and direction of travel at the start of the first subpath or the end of
/// the last one, as SVG `orient="auto"` uses.
fn end_tangent(p: &BezPath, start: bool) -> Option<(Point, Vec2)> {
    let els = p.elements();
    if start {
        let mut iter = els.iter();
        let PathEl::MoveTo(p0) = *iter.next()? else { return None };
        for el in iter {
            let cand: &[Point] = match el {
                PathEl::LineTo(a) => &[*a],
                PathEl::QuadTo(a, b) => &[*a, *b],
                PathEl::CurveTo(a, b, c) => &[*a, *b, *c],
                _ => return None,
            };
            if let Some(q) = cand.iter().find(|q| (**q - p0).hypot() > 1e-9) {
                return Some((p0, (*q - p0).normalize()));
            }
        }
        None
    } else {
        let mut prev = None;
        let mut last = None;
        for el in els {
            match *el {
                PathEl::MoveTo(a) => {
                    prev = Some(a);
                }
                PathEl::LineTo(a) => {
                    last = Some((prev?, vec![prev?], a));
                    prev = Some(a);
                }
                PathEl::QuadTo(a, b) => {
                    last = Some((prev?, vec![prev?, a], b));
                    prev = Some(b);
                }
                PathEl::CurveTo(a, b, c) => {
                    last = Some((prev?, vec![prev?, a, b], c));
                    prev = Some(c);
                }
                PathEl::ClosePath => {}
            }
        }
        let (_, ctrl, end) = last?;
        let q = ctrl.iter().rev().find(|q| (end - **q).hypot() > 1e-9)?;
        Some((end, (end - *q).normalize()))
    }
}

/// Decode a PNG or JPEG from a `data:` URI or a file path.
pub fn load_image(href: &str, base: Option<&Path>) -> Option<sk::Pixmap> {
    let bytes = if let Some(rest) = href.strip_prefix("data:") {
        let (meta, data) = rest.split_once(',')?;
        if !meta.ends_with(";base64") {
            return None;
        }
        base64_decode(data)?
    } else {
        let path = href.strip_prefix("file://").unwrap_or(href);
        let p = Path::new(path);
        let full = if p.is_absolute() { p.to_path_buf() } else { base?.join(p) };
        std::fs::read(full).ok()?
    };
    import::decode(&bytes)
}

fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut acc = 0u32;
    let mut bits = 0;
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            c if c.is_ascii_whitespace() => continue,
            _ => return None,
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;
    use rgdraw_core::kurbo::Rect;

    fn pixel(pm: &sk::Pixmap, x: u32, y: u32) -> (u8, u8, u8, u8) {
        let c = pm.pixel(x, y).unwrap().demultiply();
        (c.red(), c.green(), c.blue(), c.alpha())
    }

    #[test]
    fn base64() {
        assert_eq!(base64_decode("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(base64_decode("aGVs\nbG8").unwrap(), b"hello");
    }

    #[test]
    fn solid_rect_and_transform() {
        let mut doc = Document::new();
        let mut st = Style::default();
        st.fill = Fill::Solid(Color::rgb(255, 0, 0));
        st.line.visible = false;
        doc.symbols.push(
            Symbol::new(SymbolKind::Rect { rect: Rect::new(0.0, 0.0, 10.0, 10.0), rx: 0.0, ry: 0.0 })
                .with_style(st)
                .with_transform(Affine::translate((20.0, 20.0))),
        );
        let mut pm = sk::Pixmap::new(40, 40).unwrap();
        render(&doc, &mut pm.as_mut(), Affine::IDENTITY, &RenderOptions::default());
        assert_eq!(pixel(&pm, 25, 25), (255, 0, 0, 255));
        assert_eq!(pixel(&pm, 5, 5).3, 0);
        // Zoomed 2x: the rect now covers 40..60.
        let mut pm = sk::Pixmap::new(80, 80).unwrap();
        render(&doc, &mut pm.as_mut(), Affine::scale(2.0), &RenderOptions::default());
        assert_eq!(pixel(&pm, 50, 50), (255, 0, 0, 255));
        assert_eq!(pixel(&pm, 35, 35).3, 0);
    }

    #[test]
    fn gradient_runs_left_to_right() {
        let mut doc = Document::new();
        let mut st = Style::default();
        st.fill = Fill::Gradient(Gradient::linear(0.0, Color::BLACK, Color::WHITE));
        st.line.visible = false;
        doc.symbols.push(
            Symbol::new(SymbolKind::Rect { rect: Rect::new(0.0, 0.0, 100.0, 10.0), rx: 0.0, ry: 0.0 }).with_style(st),
        );
        let mut pm = sk::Pixmap::new(100, 10).unwrap();
        render(&doc, &mut pm.as_mut(), Affine::IDENTITY, &RenderOptions::default());
        let (l, _, _, _) = pixel(&pm, 2, 5);
        let (m, _, _, _) = pixel(&pm, 50, 5);
        let (r, _, _, _) = pixel(&pm, 97, 5);
        assert!(l < 20 && (100..160).contains(&m) && r > 235, "{l} {m} {r}");
    }

    #[test]
    fn opaque_hatch_paints_background() {
        let mut doc = Document::new();
        let mut st = Style::default();
        st.fill = Fill::Hatch { style: HatchStyle::Horizontal, color: Color::BLACK };
        st.background = Background { color: Color::rgb(0, 255, 0), opaque: true };
        st.line.visible = false;
        doc.symbols.push(
            Symbol::new(SymbolKind::Rect { rect: Rect::new(0.0, 0.0, 16.0, 16.0), rx: 0.0, ry: 0.0 }).with_style(st),
        );
        let mut pm = sk::Pixmap::new(16, 16).unwrap();
        render(&doc, &mut pm.as_mut(), Affine::IDENTITY, &RenderOptions::default());
        assert_eq!(pixel(&pm, 3, 1), (0, 255, 0, 255));
        assert_eq!(pixel(&pm, 3, 3), (0, 0, 0, 255));
        assert_eq!(pixel(&pm, 3, 11), (0, 0, 0, 255));
    }

    #[test]
    fn end_tangents() {
        let mut p = BezPath::new();
        p.move_to((0.0, 0.0));
        p.line_to((10.0, 0.0));
        p.curve_to((10.0, 5.0), (10.0, 10.0), (10.0, 10.0));
        let (s, d) = end_tangent(&p, true).unwrap();
        assert_eq!((s, d), (Point::new(0.0, 0.0), Vec2::new(1.0, 0.0)));
        let (e, d) = end_tangent(&p, false).unwrap();
        assert_eq!(e, Point::new(10.0, 10.0));
        assert!((d - Vec2::new(0.0, 1.0)).hypot() < 1e-9);
    }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod zoom_tests {
    use super::*;
    use rgdraw_core::kurbo::Rect;

    #[test]
    fn gradient_survives_view_transform() {
        let mut doc = Document::new();
        let mut st = Style::default();
        st.fill = Fill::Gradient(Gradient::linear(0.0, Color::BLACK, Color::WHITE));
        st.line.visible = false;
        doc.symbols.push(
            Symbol::new(SymbolKind::Rect { rect: Rect::new(100.0, 100.0, 200.0, 110.0), rx: 0.0, ry: 0.0 })
                .with_style(st),
        );
        for (z, ox) in [(1.0, 0.0), (0.64, 0.0), (0.64, -300.0), (2.0, 50.0)] {
            let view = Affine::scale(z) * Affine::translate((-ox, 0.0));
            let mut pm = sk::Pixmap::new(800, 300).unwrap();
            render(&doc, &mut pm.as_mut(), view, &RenderOptions::default());
            let y = (105.0 * z) as u32;
            let x0 = ((102.0 - ox) * z) as u32;
            let x1 = ((198.0 - ox) * z) as u32;
            let l = pm.pixel(x0, y).unwrap().demultiply().red();
            let r = pm.pixel(x1, y).unwrap().demultiply().red();
            assert!(l < 40 && r > 215, "zoom {z} origin {ox}: left {l} right {r}");
        }
    }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod zoom_tests2 {
    use super::*;
    use rgdraw_core::kurbo::Rect;

    /// Hatch spacing must follow the zoom (one 8 px tile = 16 device px at 2x).
    #[test]
    fn hatch_scales_with_view() {
        let mut doc = Document::new();
        let mut st = Style::default();
        st.fill = Fill::Hatch { style: HatchStyle::Horizontal, color: Color::BLACK };
        st.line.visible = false;
        doc.symbols.push(
            Symbol::new(SymbolKind::Rect { rect: Rect::new(0.0, 0.0, 32.0, 32.0), rx: 0.0, ry: 0.0 }).with_style(st),
        );
        let mut pm = sk::Pixmap::new(64, 64).unwrap();
        render(&doc, &mut pm.as_mut(), Affine::scale(2.0), &RenderOptions::default());
        let dark: Vec<u32> = (0..64).filter(|y| pm.pixel(10, *y).unwrap().alpha() > 128).collect();
        assert_eq!(dark, vec![6, 7, 22, 23, 38, 39, 54, 55]);
    }

    #[test]
    fn bitmap_fills_its_rect_when_zoomed() {
        // 2x2 red PNG as a data URI, generated by tiny-skia itself.
        let mut img = sk::Pixmap::new(2, 2).unwrap();
        img.fill(sk::Color::from_rgba8(255, 0, 0, 255));
        let png = img.encode_png().unwrap();
        const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut b64 = String::new();
        for c in png.chunks(3) {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            for i in 0..4 {
                if i <= c.len() {
                    b64.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
                } else {
                    b64.push('=');
                }
            }
        }
        let mut doc = Document::new();
        doc.symbols.push(Symbol::new(SymbolKind::Bitmap(Bitmap {
            rect: Rect::new(10.0, 10.0, 30.0, 30.0),
            href: format!("data:image/png;base64,{b64}"),
        })));
        let mut pm = sk::Pixmap::new(100, 100).unwrap();
        render(&doc, &mut pm.as_mut(), Affine::scale(3.0) * Affine::translate((-5.0, -5.0)), &RenderOptions::default());
        // Rect maps to 15..75 device px.
        let px = |x, y| pm.pixel(x, y).unwrap().demultiply();
        assert_eq!((px(20, 20).red(), px(20, 20).green()), (255, 0));
        assert_eq!((px(70, 70).red(), px(70, 70).alpha()), (255, 255));
        assert_eq!(px(10, 10).alpha(), 0);
        assert_eq!(px(80, 80).alpha(), 0);
    }
}
