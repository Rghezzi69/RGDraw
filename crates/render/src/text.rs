//! Text engine: finds fonts installed on the system, shapes text with rustybuzz and
//! turns it into glyph outlines that the renderer fills like any other shape.
//!
//! Fonts are matched the CSS way: the first family in the list that is installed
//! wins, `serif` / `sans-serif` / `monospace` / `cursive` / `fantasy` map to common
//! installed faces, and if the requested bold or italic face doesn't exist it is
//! imitated (outline thickening, or a slant). egui's bundled Ubuntu Light is always
//! available as a last resort.

use fontdb::{Database, Family, Query, Stretch, Style as FStyle, Weight, ID};
use rgdraw_core::kurbo::{Affine, BezPath, Point, Rect, Shape as _};
use rgdraw_core::model::{set_text_engine, Curve, Fill, Symbol, SymbolKind, Text, TextAlign, TextEngine};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// One laid-out line (after wrapping), in the text symbol's local coordinates.
#[derive(Clone, Debug)]
pub struct LineLayout {
    /// Which paragraph (`Text::lines` entry) this line belongs to.
    pub para: usize,
    /// Byte offset in the paragraph where this line starts.
    pub start: usize,
    pub text: String,
    /// Left end of the line after justification.
    pub x: f64,
    pub baseline: f64,
    pub width: f64,
    /// Caret stops: (byte offset in the paragraph, x), sorted, ending at the line end.
    pub carets: Vec<(usize, f64)>,
}

/// A caret stop on text that runs along a path.
#[derive(Clone, Copy, Debug)]
pub struct PathCaret {
    pub para: usize,
    pub off: usize,
    pub point: Point,
    /// Direction of the path there, radians.
    pub angle: f64,
}

#[derive(Clone, Debug)]
pub struct TextLayout {
    /// Lines for ordinary text (empty for text on a path).
    pub lines: Vec<LineLayout>,
    /// Caret stops for text on a path (empty otherwise).
    pub path_carets: Vec<PathCaret>,
    /// Glyph outlines plus underlines, ready to fill (non-zero winding).
    pub outline: BezPath,
    pub ascent: f64,
    pub descent: f64,
    /// Layout box: widest line (or the paragraph width), first ascent to last descent.
    /// For text on a path, the box around the glyphs.
    pub bounds: Rect,
    /// The bold face wasn't installed, so the renderer thickens the outline.
    pub synthetic_bold: bool,
    /// Name of the face actually used.
    pub face: String,
}

impl TextLayout {
    /// The caret nearest to `p` (local coordinates): (paragraph, byte offset).
    pub fn hit(&self, p: Point) -> (usize, usize) {
        if !self.path_carets.is_empty() {
            return self
                .path_carets
                .iter()
                .min_by(|a, b| (a.point - p).hypot().total_cmp(&(b.point - p).hypot()))
                .map_or((0, 0), |c| (c.para, c.off));
        }
        let line = self
            .lines
            .iter()
            .enumerate()
            .min_by(|a, b| (a.1.baseline - p.y).abs().total_cmp(&(b.1.baseline - p.y).abs()))
            .map(|(i, _)| i)
            .unwrap_or(0);
        self.hit_line(line, p.x)
    }

    /// The caret nearest to x on visual line `line`.
    pub fn hit_line(&self, line: usize, x: f64) -> (usize, usize) {
        let Some(l) = self.lines.get(line) else { return (0, 0) };
        let off = l.carets.iter().min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs())).map_or(l.start, |c| c.0);
        (l.para, off)
    }

    /// The visual line holding the caret at (paragraph, offset).
    pub fn line_index(&self, para: usize, off: usize) -> Option<usize> {
        self.lines.iter().position(|l| l.para == para && off >= l.start && off <= l.start + l.text.len())
    }

    /// Where to draw the caret: baseline point and the "up" direction (unit vector).
    pub fn caret(&self, para: usize, off: usize) -> Option<(Point, rgdraw_core::kurbo::Vec2)> {
        if !self.path_carets.is_empty() {
            let c =
                self.path_carets.iter().rev().find(|c| (c.para, c.off) <= (para, off)).or(self.path_carets.first())?;
            let up = rgdraw_core::kurbo::Vec2::new(c.angle.sin(), -c.angle.cos());
            return Some((c.point, up));
        }
        let l = &self.lines[self.line_index(para, off)?];
        let x = l.carets.iter().rev().find(|c| c.0 <= off).map_or(l.x, |c| c.1);
        Some((Point::new(x, l.baseline), rgdraw_core::kurbo::Vec2::new(0.0, -1.0)))
    }
}

struct Engine {
    db: Database,
    /// Installed family names, sorted, for the font menu.
    families: Vec<String>,
    resolved: Mutex<HashMap<(String, bool, bool), Option<ID>>>,
    cache: Mutex<HashMap<Key, Arc<TextLayout>>>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    lines: Vec<String>,
    family: String,
    size: u64,
    bold: bool,
    italic: bool,
    underline: bool,
    align: u8,
    spacing: u64,
    origin: (u64, u64),
    wrap: Option<u64>,
    /// Path data as text (BezPath isn't hashable).
    path: Option<String>,
}

fn engine() -> &'static Engine {
    static E: OnceLock<Engine> = OnceLock::new();
    E.get_or_init(|| {
        let mut db = Database::new();
        db.load_system_fonts();
        db.load_font_data(epaint_default_fonts::UBUNTU_LIGHT.to_vec());
        let mut families: Vec<String> = db.faces().filter_map(|f| f.families.first().map(|(n, _)| n.clone())).collect();
        families.sort_by_key(|f| f.to_lowercase());
        families.dedup();
        let has = |name: &str| families.iter().any(|f| f.eq_ignore_ascii_case(name));
        let pick = |cands: &[&str]| cands.iter().find(|c| has(c)).map(|c| c.to_string());
        if let Some(f) =
            pick(&["Arial", "Helvetica", "Liberation Sans", "DejaVu Sans", "Noto Sans", "Segoe UI", "Ubuntu"])
        {
            db.set_sans_serif_family(f);
        }
        if let Some(f) = pick(&["Times New Roman", "Times", "Liberation Serif", "DejaVu Serif", "Noto Serif"]) {
            db.set_serif_family(f);
        }
        if let Some(f) = pick(&[
            "Courier New",
            "Courier",
            "Liberation Mono",
            "DejaVu Sans Mono",
            "Noto Sans Mono",
            "Consolas",
            "Menlo",
        ]) {
            db.set_monospace_family(f);
        }
        if let Some(f) = pick(&["Comic Sans MS", "Comic Relief", "Comic Neue", "URW Chancery L"]) {
            db.set_cursive_family(f);
        }
        if let Some(f) = pick(&["Impact", "Anton", "Papyrus"]) {
            db.set_fantasy_family(f);
        }
        Engine { db, families, resolved: Mutex::new(HashMap::new()), cache: Mutex::new(HashMap::new()) }
    })
}

/// Make text measurement available to the document model (hit testing, bounds).
/// Cheap to call repeatedly.
pub fn install() {
    set_text_engine(TextEngine {
        measure: |t| Some(layout(t).bounds),
        lines: |t| Some(layout(t).lines.iter().map(|l| (l.para, l.text.clone())).collect()),
    });
}

/// Load the font list now (it takes a moment on systems with many fonts).
pub fn warm_up() {
    let _ = engine();
}

/// Installed font families, for the font menu.
pub fn families() -> &'static [String] {
    &engine().families
}

/// Split a CSS `font-family` list into names, unquoted.
pub fn family_list(css: &str) -> Vec<String> {
    css.split(',').map(|f| f.trim().trim_matches(['"', '\'']).trim().to_string()).filter(|f| !f.is_empty()).collect()
}

fn resolve(e: &Engine, family: &str, bold: bool, italic: bool) -> Option<ID> {
    let key = (family.to_string(), bold, italic);
    if let Some(r) = e.resolved.lock().unwrap().get(&key) {
        return *r;
    }
    let names = family_list(family);
    let mut fams: Vec<Family> = names
        .iter()
        .map(|n| match n.to_ascii_lowercase().as_str() {
            "serif" => Family::Serif,
            "sans-serif" => Family::SansSerif,
            "monospace" => Family::Monospace,
            "cursive" => Family::Cursive,
            "fantasy" => Family::Fantasy,
            _ => Family::Name(n),
        })
        .collect();
    fams.push(Family::SansSerif);
    let q = Query {
        families: &fams,
        weight: if bold { Weight::BOLD } else { Weight::NORMAL },
        stretch: Stretch::Normal,
        style: if italic { FStyle::Italic } else { FStyle::Normal },
    };
    let id = e.db.query(&q).or_else(|| e.db.faces().next().map(|f| f.id));
    e.resolved.lock().unwrap().insert(key, id);
    id
}

/// Lay out a text symbol (cached).
pub fn layout(t: &Text) -> Arc<TextLayout> {
    let e = engine();
    let key = Key {
        lines: t.lines.clone(),
        family: t.font.family.clone(),
        size: t.font.size.to_bits(),
        bold: t.font.bold,
        italic: t.font.italic,
        underline: t.font.underline,
        align: t.align as u8,
        spacing: t.line_spacing.to_bits(),
        origin: (t.origin.x.to_bits(), t.origin.y.to_bits()),
        wrap: t.wrap_width.map(f64::to_bits),
        path: t.path.as_ref().map(|p| format!("{:?}", p.elements())),
    };
    if let Some(l) = e.cache.lock().unwrap().get(&key) {
        return l.clone();
    }
    let l = Arc::new(compute(e, t));
    let mut c = e.cache.lock().unwrap();
    if c.len() > 512 {
        c.clear();
    }
    c.insert(key, l.clone());
    l
}

struct Builder<'a> {
    path: &'a mut BezPath,
    /// Font units to local coordinates for the current glyph.
    m: Affine,
}

impl ttf_parser::OutlineBuilder for Builder<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(self.m * Point::new(x as f64, y as f64));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(self.m * Point::new(x as f64, y as f64));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.path.quad_to(self.m * Point::new(x1 as f64, y1 as f64), self.m * Point::new(x as f64, y as f64));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.path.curve_to(
            self.m * Point::new(x1 as f64, y1 as f64),
            self.m * Point::new(x2 as f64, y2 as f64),
            self.m * Point::new(x as f64, y as f64),
        );
    }
    fn close(&mut self) {
        self.path.close_path();
    }
}

/// Glyphs of one shaped run: (glyph id, x before it, advance, x/y offsets), font units
/// already scaled to px.
struct Run {
    glyphs: Vec<(u16, f64, f64, f64, f64)>,
    /// (byte offset, x) caret stops, ending at the run's end.
    carets: Vec<(usize, f64)>,
    width: f64,
}

fn shape(face: &rustybuzz::Face, text: &str, k: f64) -> Run {
    let mut buf = rustybuzz::UnicodeBuffer::new();
    buf.push_str(text);
    let g = rustybuzz::shape(face, &[], buf);
    let mut pen = 0.0;
    let mut glyphs = Vec::new();
    let mut carets: Vec<(usize, f64)> = Vec::new();
    for (gi, gp) in g.glyph_infos().iter().zip(g.glyph_positions()) {
        let cluster = gi.cluster as usize;
        if carets.last().is_none_or(|c| c.0 < cluster) {
            carets.push((cluster, pen));
        }
        let adv = gp.x_advance as f64 * k;
        glyphs.push((gi.glyph_id as u16, pen, adv, gp.x_offset as f64 * k, gp.y_offset as f64 * k));
        pen += adv;
    }
    carets.push((text.len(), pen));
    carets.dedup_by_key(|c| c.0);
    Run { glyphs, carets, width: pen }
}

/// Greedy word wrap of one paragraph: byte ranges of its lines (spaces at the breaks
/// are dropped). A word longer than the width gets a line of its own.
fn wrap(text: &str, carets: &[(usize, f64)], width: f64) -> Vec<(usize, usize)> {
    let x_at = |b: usize| carets.iter().rev().find(|c| c.0 <= b).map_or(0.0, |c| c.1);
    let spaces: Vec<usize> = text.char_indices().filter(|(_, c)| *c == ' ').map(|(i, _)| i).collect();
    let mut out = Vec::new();
    let mut start = 0;
    let mut last_fit: Option<usize> = None;
    let mut k = 0;
    while k < spaces.len() {
        let sp = spaces[k];
        if sp < start {
            k += 1;
            continue;
        }
        if x_at(sp) - x_at(start) <= width {
            last_fit = Some(sp);
            k += 1;
        } else if let Some(b) = last_fit.take() {
            out.push((start, b));
            start = b + 1;
        } else {
            out.push((start, sp));
            start = sp + 1;
            k += 1;
        }
    }
    if x_at(text.len()) - x_at(start) > width {
        if let Some(b) = last_fit.filter(|b| *b >= start) {
            out.push((start, b));
            start = b + 1;
        }
    }
    out.push((start, text.len()));
    out
}

/// A polyline version of a path with distances along it, for placing glyphs.
struct Walker {
    pts: Vec<(Point, f64)>,
}

impl Walker {
    fn new(p: &BezPath) -> Walker {
        let mut pts: Vec<(Point, f64)> = Vec::new();
        let mut first = None;
        rgdraw_core::kurbo::flatten(p, 0.05, |el| {
            let q = match el {
                rgdraw_core::kurbo::PathEl::MoveTo(q) => {
                    first = Some(q);
                    q
                }
                rgdraw_core::kurbo::PathEl::LineTo(q) => q,
                rgdraw_core::kurbo::PathEl::ClosePath => match first {
                    Some(f) => f,
                    None => return,
                },
                _ => return,
            };
            let d = pts.last().map_or(0.0, |(l, d)| d + (q - *l).hypot());
            pts.push((q, d));
        });
        Walker { pts }
    }

    fn length(&self) -> f64 {
        self.pts.last().map_or(0.0, |p| p.1)
    }

    /// Point and direction at distance `s` along the path.
    fn at(&self, s: f64) -> Option<(Point, f64)> {
        if self.pts.len() < 2 {
            return None;
        }
        let i = self.pts.partition_point(|p| p.1 < s).clamp(1, self.pts.len() - 1);
        let ((a, da), (b, db)) = (self.pts[i - 1], self.pts[i]);
        let t = if db > da { ((s - da) / (db - da)).clamp(0.0, 1.0) } else { 0.0 };
        // Zero-length steps (joins) take the direction of the next real step.
        let mut j = i;
        while j + 1 < self.pts.len() && (self.pts[j].0 - self.pts[j - 1].0).hypot() < 1e-9 {
            j += 1;
        }
        let dir = self.pts[j].0 - self.pts[j - 1].0;
        Some((a.lerp(b, t), dir.y.atan2(dir.x)))
    }
}

fn compute(e: &Engine, t: &Text) -> TextLayout {
    let size = t.font.size.max(0.1);
    let empty = || TextLayout {
        lines: t
            .lines
            .iter()
            .enumerate()
            .map(|(i, l)| LineLayout {
                para: i,
                start: 0,
                text: l.clone(),
                x: t.origin.x,
                baseline: t.origin.y + i as f64 * t.line_height(),
                width: 0.0,
                carets: vec![(0, t.origin.x)],
            })
            .collect(),
        path_carets: Vec::new(),
        outline: BezPath::new(),
        ascent: size * 0.8,
        descent: size * 0.2,
        bounds: t.estimated_bounds(),
        synthetic_bold: false,
        face: String::new(),
    };
    let Some(id) = resolve(e, &t.font.family, t.font.bold, t.font.italic) else { return empty() };
    let info = e.db.face(id).unwrap();
    let synthetic_bold = t.font.bold && info.weight.0 < 600;
    let synthetic_italic = t.font.italic && info.style == FStyle::Normal;
    let face_name = info.families.first().map(|f| f.0.clone()).unwrap_or_default();
    let skew = if synthetic_italic { 0.2 } else { 0.0 };

    e.db.with_face_data(id, |data, index| {
        let face = rustybuzz::Face::from_slice(data, index)?;
        let k = size / face.units_per_em() as f64;
        let ascent = face.ascender() as f64 * k;
        let descent = -(face.descender() as f64) * k;
        let mut outline = BezPath::new();
        // Glyph `g` with its origin mapped by `place` (glyph space is y-down px).
        let draw_glyph = |out: &mut BezPath, g: u16, place: Affine| {
            let m = place * Affine::new([k, 0.0, skew * k, -k, 0.0, 0.0]);
            let mut b = Builder { path: out, m };
            let _ = face.outline_glyph(ttf_parser::GlyphId(g), &mut b);
        };

        if let Some(path) = &t.path {
            let joined = t.joined();
            let run = shape(&face, &joined, k);
            let walk = Walker::new(path);
            let len = walk.length();
            let s0 = match t.align {
                TextAlign::Left => 0.0,
                TextAlign::Center => (len - run.width) / 2.0,
                TextAlign::Right => len - run.width,
            };
            for &(g, x, adv, xo, yo) in &run.glyphs {
                let mid = s0 + x + adv / 2.0;
                // As in SVG, glyphs whose middle falls off the path aren't drawn.
                if !(0.0..=len).contains(&mid) {
                    continue;
                }
                if let Some((p, ang)) = walk.at(mid) {
                    let place = Affine::translate(p.to_vec2())
                        * Affine::rotate(ang)
                        * Affine::translate((-adv / 2.0 + xo, -yo));
                    draw_glyph(&mut outline, g, place);
                }
            }
            // Caret stops, mapped from the joined string back to paragraphs.
            let mut starts = Vec::new();
            let mut acc = 0;
            for l in &t.lines {
                starts.push(acc);
                acc += l.len() + 1;
            }
            let path_carets = run
                .carets
                .iter()
                .filter_map(|&(b, x)| {
                    let para = starts.iter().rposition(|s| *s <= b).unwrap_or(0);
                    let (p, angle) = walk.at((s0 + x).clamp(0.0, len))?;
                    Some(PathCaret { para, off: b - starts[para], point: p, angle })
                })
                .collect();
            let bounds = if outline.elements().is_empty() { path.bounding_box() } else { outline.bounding_box() };
            return Some(TextLayout {
                lines: Vec::new(),
                path_carets,
                outline,
                ascent,
                descent,
                bounds,
                synthetic_bold,
                face: face_name,
            });
        }

        let underline = face.underline_metrics();
        let mut lines = Vec::new();
        for (para, text) in t.lines.iter().enumerate() {
            let ranges = match t.wrap_width {
                Some(w) if w > 0.0 => wrap(text, &shape(&face, text, k).carets, w),
                _ => vec![(0, text.len())],
            };
            for (a, b) in ranges {
                let seg = &text[a..b];
                let run = shape(&face, seg, k);
                let baseline = t.origin.y + lines.len() as f64 * t.line_height();
                let x0 = match t.align {
                    TextAlign::Left => t.origin.x,
                    TextAlign::Center => t.origin.x - run.width / 2.0,
                    TextAlign::Right => t.origin.x - run.width,
                };
                for &(g, x, _, xo, yo) in &run.glyphs {
                    draw_glyph(&mut outline, g, Affine::translate((x0 + x + xo, baseline - yo)));
                }
                if t.font.underline && run.width > 0.0 {
                    let (pos, thick) = underline
                        .map(|u| (u.position as f64 * k, (u.thickness as f64 * k).max(0.5)))
                        .unwrap_or((-size * 0.1, size / 14.0));
                    let y = baseline - pos - thick / 2.0;
                    outline.extend(Rect::new(x0, y, x0 + run.width, y + thick).path_elements(0.1));
                }
                let carets = run.carets.iter().map(|&(o, x)| (a + o, x0 + x)).collect();
                lines.push(LineLayout {
                    para,
                    start: a,
                    text: seg.to_string(),
                    x: x0,
                    baseline,
                    width: run.width,
                    carets,
                });
            }
        }
        let mut x0 = lines.iter().map(|l| l.x).fold(f64::INFINITY, f64::min);
        let mut x1 = lines.iter().map(|l| l.x + l.width).fold(f64::NEG_INFINITY, f64::max);
        if let Some(w) = t.wrap_width.filter(|w| *w > 0.0) {
            // The paragraph box, so an unfilled box can still be picked and seen.
            let (bx0, bx1) = match t.align {
                TextAlign::Left => (t.origin.x, t.origin.x + w),
                TextAlign::Center => (t.origin.x - w / 2.0, t.origin.x + w / 2.0),
                TextAlign::Right => (t.origin.x - w, t.origin.x),
            };
            x0 = x0.min(bx0);
            x1 = x1.max(bx1);
        }
        let first = lines.first().map_or(t.origin.y, |l| l.baseline);
        let last = lines.last().map_or(t.origin.y, |l| l.baseline);
        let bounds = Rect::new(x0, first - ascent, x1.max(x0), last + descent);
        Some(TextLayout {
            lines,
            path_carets: Vec::new(),
            outline,
            ascent,
            descent,
            bounds,
            synthetic_bold,
            face: face_name,
        })
    })
    .flatten()
    .unwrap_or_else(empty)
}

/// Change > Convert to Curves: the text's outlines as a curve symbol with the same
/// fill (and outline, if the text had one).
pub fn to_curve(sym: &Symbol) -> Option<Symbol> {
    let SymbolKind::Text(t) = &sym.kind else { return None };
    let lay = layout(t);
    if lay.outline.elements().is_empty() {
        return None;
    }
    let mut style = sym.style.clone();
    if !Text::outlined(&style) {
        style.line.visible = false;
    }
    style.fill_rule = rgdraw_core::model::FillRule::NonZero;
    if matches!(style.fill, Fill::None) && !style.line.visible {
        style.line.visible = true;
    }
    Some(Symbol {
        id: sym.id.clone(),
        name: sym.name.clone(),
        transform: sym.transform,
        style,
        kind: SymbolKind::Curve(Curve { path: lay.outline.clone(), nodes: vec![], connected: false, chain: false }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Text {
        let mut t = Text::new(Point::new(100.0, 100.0), s);
        t.font.size = 20.0;
        t
    }

    #[test]
    fn lays_out_with_real_glyphs() {
        let l = layout(&text("Hello"));
        assert!(!l.outline.elements().is_empty(), "no glyphs from {}", l.face);
        assert!(l.lines[0].width > 20.0 && l.lines[0].width < 100.0, "{}", l.lines[0].width);
        assert!(l.bounds.y0 < 100.0 && l.bounds.y1 > 100.0);
        assert_eq!(l.lines[0].carets.len(), 6);
        assert!(l.lines[0].carets.windows(2).all(|w| w[0].1 < w[1].1));
    }

    #[test]
    fn size_alignment_and_lines() {
        let small = layout(&text("Draw")).lines[0].width;
        let mut big = text("Draw");
        big.font.size = 40.0;
        assert!((layout(&big).lines[0].width / small - 2.0).abs() < 1e-6);

        let mut c = text("Draw");
        c.align = TextAlign::Center;
        let lc = layout(&c);
        assert!(((lc.bounds.x0 + lc.bounds.x1) / 2.0 - 100.0).abs() < 1e-6);
        let mut r = text("Draw");
        r.align = TextAlign::Right;
        assert!((layout(&r).bounds.x1 - 100.0).abs() < 1e-6);

        let two = layout(&text("one\ntwo"));
        assert_eq!(two.lines.len(), 2);
        assert!((two.lines[1].baseline - two.lines[0].baseline - 24.0).abs() < 1e-9);
    }

    #[test]
    fn caret_hit_round_trip() {
        let l = layout(&text("abc\ndef"));
        let (p, up) = l.caret(1, 2).unwrap();
        assert_eq!(up, rgdraw_core::kurbo::Vec2::new(0.0, -1.0));
        assert_eq!(l.hit(Point::new(p.x + 0.5, p.y - 3.0)), (1, 2));
        assert_eq!(l.hit(Point::new(-1000.0, 0.0)), (0, 0));
    }

    #[test]
    fn wrapping_breaks_at_spaces_within_width() {
        let mut t = text("the quick brown fox jumps over the lazy dog");
        let one_line = layout(&t).lines[0].width;
        t.wrap_width = Some(one_line / 3.0);
        let l = layout(&t);
        assert!(l.lines.len() >= 3, "{} lines", l.lines.len());
        assert!(l.lines.iter().all(|x| x.para == 0));
        assert!(l.lines.iter().all(|x| x.width <= one_line / 3.0 + 1e-6 || !x.text.contains(' ')));
        // Rejoining the lines gives the paragraph back.
        let rejoined: Vec<&str> = l.lines.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(rejoined.join(" "), t.lines[0]);
        // Carets are paragraph offsets: the last line's end is the paragraph's end.
        assert_eq!(l.lines.last().unwrap().carets.last().unwrap().0, t.lines[0].len());
        // Bounds cover the paragraph box.
        assert!((l.bounds.width() - one_line / 3.0).abs() < 1e-6 || l.bounds.width() > one_line / 3.0);
        // The model sees the wrapped lines through the engine hook.
        install();
        assert_eq!(t.visual_lines().len(), l.lines.len());
        // A single word longer than the width stays whole.
        let mut long = text("Supercalifragilistic");
        long.wrap_width = Some(5.0);
        assert_eq!(layout(&long).lines.len(), 1);
    }

    #[test]
    fn text_follows_a_path() {
        let mut t = text("Around");
        let mut p = BezPath::new();
        p.move_to((0.0, 0.0));
        p.line_to((0.0, 300.0)); // straight down: glyphs rotated 90 degrees
        t.path = Some(p);
        let l = layout(&t);
        assert!(l.lines.is_empty());
        assert!(!l.outline.elements().is_empty());
        let b = l.outline.bounding_box();
        assert!(b.height() > b.width(), "{b:?}");
        assert!(b.x0 > -20.0 && b.x1 < 20.0);
        // Carets run down the path, one per letter plus the end.
        assert_eq!(l.path_carets.len(), 7);
        assert!(l.path_carets.windows(2).all(|w| w[1].point.y > w[0].point.y));
        let (_, up) = l.caret(0, 3).unwrap();
        assert!((up.x - 1.0).abs() < 1e-9, "{up:?}");
        assert_eq!(l.hit(l.path_carets[4].point), (0, 4));
        // Centred: the middle of the text sits at the middle of the path.
        t.align = TextAlign::Center;
        let c = layout(&t).outline.bounding_box();
        assert!((c.center().y - 150.0).abs() < 2.0, "{c:?}");
        // Glyphs beyond the path's end are dropped.
        let mut short = text("Much too long for this path");
        let mut sp = BezPath::new();
        sp.move_to((0.0, 0.0));
        sp.line_to((30.0, 0.0));
        short.path = Some(sp);
        assert!(layout(&short).outline.bounding_box().x1 < 45.0);
    }

    #[test]
    fn missing_font_falls_back_and_generic_names_work() {
        let mut t = text("Fallback");
        t.font.family = "No Such Font Anywhere, sans-serif".into();
        assert!(!layout(&t).outline.elements().is_empty());
        t.font.family = "monospace".into();
        let l = layout(&t);
        // Monospace: every letter the same width.
        let c = &l.lines[0].carets;
        let w0 = c[1].1 - c[0].1;
        assert!(c.windows(2).all(|w| (w[1].1 - w[0].1 - w0).abs() < 1e-6), "{} not monospaced", l.face);
    }

    #[test]
    fn underline_adds_a_bar_and_convert_to_curves() {
        let plain = layout(&text("u")).outline.elements().len();
        let mut t = text("u");
        t.font.underline = true;
        assert!(layout(&t).outline.elements().len() > plain);
        let mut sym = Symbol::new(SymbolKind::Text(text("Hi")));
        sym.style.fill = Fill::Solid(rgdraw_core::Color::BLACK);
        let c = to_curve(&sym).unwrap();
        assert!(matches!(c.kind, SymbolKind::Curve(_)));
        assert!(!c.style.line.visible);
    }

    #[test]
    fn measure_hook_drives_model_bounds() {
        install();
        let t = text("Measured");
        assert_eq!(t.bounds(), layout(&t).bounds);
    }
}
