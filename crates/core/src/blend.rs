//! Change > Blend: intermediate symbols between two symbols, morphing both the
//! outline and the line and fill attributes.
//!
//! Both outlines are taken in page coordinates and turned into matching lists of
//! cubic segments: subpaths are paired in order, the shorter list of segments is
//! lengthened by splitting its longest segments, and closed outlines are turned to
//! start at the best-matching point. "Reverse Points" runs the second symbol's
//! outline the other way, which fixes blends that twist.

use crate::color::Color;
use crate::edit::Selection;
use crate::model::*;
use crate::reshape::{NodePath, SubPath};
use kurbo::{Affine, BezPath, CubicBez, ParamCurve, PathSeg, Point, Shape};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlendError {
    NeedTwo,
    /// Text, groups and bitmaps can't be blended.
    NotBlendable(&'static str),
}

impl std::fmt::Display for BlendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BlendError::NeedTwo => write!(f, "select exactly two symbols to blend"),
            BlendError::NotBlendable(k) => write!(f, "{k} symbols can't be blended (convert text to curves first)"),
        }
    }
}

/// Whether a symbol can take part in a blend.
pub fn blendable(s: &Symbol) -> Result<(), BlendError> {
    match &s.kind {
        SymbolKind::Text(_) => Err(BlendError::NotBlendable("Text")),
        SymbolKind::Group(_) => Err(BlendError::NotBlendable("Grouped")),
        SymbolKind::Bitmap(_) => Err(BlendError::NotBlendable("Bitmap")),
        _ => Ok(()),
    }
}

/// One subpath as cubic segments; a closed one ends where it starts.
#[derive(Clone, Debug)]
struct Segs {
    segs: Vec<CubicBez>,
    closed: bool,
}

fn to_cubic(seg: PathSeg) -> CubicBez {
    match seg {
        PathSeg::Line(l) => CubicBez::new(l.p0, l.p0.lerp(l.p1, 1.0 / 3.0), l.p0.lerp(l.p1, 2.0 / 3.0), l.p1),
        PathSeg::Quad(q) => q.raise(),
        PathSeg::Cubic(c) => c,
    }
}

fn segs_of(sp: &SubPath) -> Segs {
    let segs = if sp.nodes.len() == 1 {
        // A lone point: one zero-length segment so it can still be paired.
        let p = sp.nodes[0].p;
        vec![CubicBez::new(p, p, p, p)]
    } else {
        (0..sp.segment_count()).map(|j| to_cubic(sp.segment(j))).collect()
    };
    Segs { segs, closed: sp.closed }
}

fn seg_len(c: &CubicBez) -> f64 {
    (c.p1 - c.p0).hypot() + (c.p2 - c.p1).hypot() + (c.p3 - c.p2).hypot()
}

impl Segs {
    /// Split the longest segments in half until there are `n`.
    fn lengthen(&mut self, n: usize) {
        while self.segs.len() < n {
            let (i, _) = self.segs.iter().enumerate().max_by(|a, b| seg_len(a.1).total_cmp(&seg_len(b.1))).unwrap();
            let c = self.segs[i];
            let (a, b) = (c.subsegment(0.0..0.5), c.subsegment(0.5..1.0));
            self.segs.splice(i..=i, [a, b]);
        }
    }

    /// Open a closed outline at its start (its end already meets the start).
    fn open(&mut self) {
        self.closed = false;
    }

    fn reverse(&mut self) {
        self.segs.reverse();
        for c in &mut self.segs {
            *c = CubicBez::new(c.p3, c.p2, c.p1, c.p0);
        }
    }

    fn rotate(&mut self, r: usize) {
        self.segs.rotate_left(r);
    }

    fn starts(&self) -> impl Iterator<Item = Point> + Clone + '_ {
        self.segs.iter().map(|c| c.p0)
    }

    /// Signed area of the polygon through the segment starts (sign = direction).
    fn signed_area(&self) -> f64 {
        let pts: Vec<Point> = self.starts().collect();
        (0..pts.len()).map(|i| pts[i].to_vec2().cross(pts[(i + 1) % pts.len()].to_vec2())).sum::<f64>() / 2.0
    }

    fn centroid(&self) -> Point {
        let n = self.segs.len().max(1) as f64;
        let s = self.starts().fold(kurbo::Vec2::ZERO, |acc, p| acc + p.to_vec2());
        (s / n).to_point()
    }

    fn degenerate_like(other: &Segs, at: Point) -> Segs {
        Segs { segs: vec![CubicBez::new(at, at, at, at); other.segs.len()], closed: other.closed }
    }
}

fn subpaths(s: &Symbol) -> Vec<Segs> {
    let Some(outline) = s.kind.outline() else { return Vec::new() };
    let np = NodePath::from_bez(&(s.transform * outline), &[]);
    np.subpaths.iter().filter(|sp| !sp.nodes.is_empty()).map(segs_of).collect()
}

/// Pair up two outlines so their segments correspond one to one.
fn match_outlines(mut a: Vec<Segs>, mut b: Vec<Segs>, reverse: bool) -> Vec<(Segs, Segs)> {
    let ca = a.first().map(|s| s.centroid()).unwrap_or(Point::ORIGIN);
    let cb = b.first().map(|s| s.centroid()).unwrap_or(Point::ORIGIN);
    // Extra subpaths blend to or from a point at the other symbol's centre.
    while a.len() < b.len() {
        let like = &b[a.len()];
        a.push(Segs::degenerate_like(like, ca));
    }
    while b.len() < a.len() {
        let like = &a[b.len()];
        b.push(Segs::degenerate_like(like, cb));
    }
    a.into_iter()
        .zip(b)
        .map(|(mut x, mut y)| {
            if x.closed != y.closed {
                x.open();
                y.open();
            }
            // At least 16 segments each, so closed outlines can be lined up finely
            // (a square's corners then have counterparts on a circle).
            let n = x.segs.len().max(y.segs.len()).max(if x.closed && y.closed { 16 } else { 1 });
            x.lengthen(n);
            y.lengthen(n);
            if x.closed && y.closed {
                // Run both outlines the same way round (Reverse Points flips this).
                if (x.signed_area() > 0.0) != (y.signed_area() > 0.0) {
                    y.reverse();
                }
                if reverse {
                    y.reverse();
                }
                // Start the second outline at the point that best matches the first,
                // comparing shapes about their own centres so distance apart doesn't matter.
                let (cx, cy) = (x.centroid(), y.centroid());
                let best = (0..n)
                    .min_by(|&r1, &r2| {
                        let cost = |r: usize| -> f64 {
                            x.starts()
                                .zip(y.starts().cycle().skip(r))
                                .map(|(p, q)| ((p - cx) - (q - cy)).hypot2())
                                .sum()
                        };
                        cost(r1).total_cmp(&cost(r2))
                    })
                    .unwrap_or(0);
                y.rotate(best);
            } else if reverse {
                y.reverse();
            }
            (x, y)
        })
        .collect()
}

fn lerp_pt(a: Point, b: Point, t: f64) -> Point {
    a.lerp(b, t)
}

fn lerp_path(pairs: &[(Segs, Segs)], t: f64) -> BezPath {
    let mut p = BezPath::new();
    for (x, y) in pairs {
        for (i, (c, d)) in x.segs.iter().zip(&y.segs).enumerate() {
            if i == 0 {
                p.move_to(lerp_pt(c.p0, d.p0, t));
            }
            p.curve_to(lerp_pt(c.p1, d.p1, t), lerp_pt(c.p2, d.p2, t), lerp_pt(c.p3, d.p3, t));
        }
        if x.closed && y.closed {
            p.close_path();
        }
    }
    p
}

pub fn lerp_color(a: Color, b: Color, t: f64) -> Color {
    let l = |x: u8, y: u8| (x as f64 + (y as f64 - x as f64) * t).round().clamp(0.0, 255.0) as u8;
    Color::rgba(l(a.r, b.r), l(a.g, b.g), l(a.b, b.b), l(a.a, b.a))
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// The fill's main colour, for blending against a fill of another kind.
fn fill_color(f: &Fill) -> Option<Color> {
    match f {
        Fill::None => None,
        Fill::Solid(c) => Some(*c),
        Fill::Hatch { color, .. } | Fill::Pattern { color, .. } => Some(*color),
        Fill::Gradient(g) => g.stops.first().map(|s| s.1),
    }
}

fn lerp_fill(a: &Fill, b: &Fill, t: f64) -> Fill {
    match (a, b) {
        (Fill::Solid(x), Fill::Solid(y)) => Fill::Solid(lerp_color(*x, *y, t)),
        // Unfilled fades from (or to) a transparent version of the other colour.
        (Fill::None, Fill::Solid(y)) => Fill::Solid(lerp_color(y.with_opacity(0.0), *y, t)),
        (Fill::Solid(x), Fill::None) => Fill::Solid(lerp_color(*x, x.with_opacity(0.0), t)),
        (Fill::Hatch { style: s1, color: c1 }, Fill::Hatch { style: s2, color: c2 }) if s1 == s2 => {
            Fill::Hatch { style: *s1, color: lerp_color(*c1, *c2, t) }
        }
        (Fill::Pattern { bits: b1, color: c1 }, Fill::Pattern { bits: b2, color: c2 }) if b1 == b2 => {
            Fill::Pattern { bits: *b1, color: lerp_color(*c1, *c2, t) }
        }
        (Fill::Gradient(g1), Fill::Gradient(g2)) if g1.stops.len() == g2.stops.len() => {
            let kind = match (g1.kind, g2.kind) {
                (GradientKind::Linear { start: s1, end: e1 }, GradientKind::Linear { start: s2, end: e2 }) => {
                    GradientKind::Linear { start: lerp_pt(s1, s2, t), end: lerp_pt(e1, e2, t) }
                }
                (
                    GradientKind::Radial { center: c1, radius: r1, focus: f1 },
                    GradientKind::Radial { center: c2, radius: r2, focus: f2 },
                ) => GradientKind::Radial {
                    center: lerp_pt(c1, c2, t),
                    radius: lerp(r1, r2, t),
                    focus: lerp_pt(f1, f2, t),
                },
                (k1, k2) => {
                    if t < 0.5 {
                        k1
                    } else {
                        k2
                    }
                }
            };
            let stops =
                g1.stops.iter().zip(&g2.stops).map(|(x, y)| (lerp(x.0, y.0, t), lerp_color(x.1, y.1, t))).collect();
            Fill::Gradient(Gradient { kind, stops })
        }
        // Different kinds: blend the main colour as a solid fill.
        (x, y) => match (fill_color(x), fill_color(y)) {
            (Some(c1), Some(c2)) => Fill::Solid(lerp_color(c1, c2, t)),
            _ => {
                if t < 0.5 {
                    x.clone()
                } else {
                    y.clone()
                }
            }
        },
    }
}

fn lerp_style(a: &Style, b: &Style, t: f64) -> Style {
    let near = if t < 0.5 { a } else { b };
    let (la, lb) = (&a.line, &b.line);
    let width = match (la.width, lb.width) {
        (LineWidth::Hairline, LineWidth::Hairline) => LineWidth::Hairline,
        (x, y) => {
            let w = |v: LineWidth| if let LineWidth::Width(w) = v { w } else { 0.0 };
            LineWidth::Width(lerp(w(x), w(y), t))
        }
    };
    // An invisible line fades from (or to) a transparent version of the other.
    let (ca, cb) = match (la.visible, lb.visible) {
        (true, false) => (la.color, la.color.with_opacity(0.0)),
        (false, true) => (lb.color.with_opacity(0.0), lb.color),
        _ => (la.color, lb.color),
    };
    Style {
        line: LineStyle {
            visible: la.visible || lb.visible,
            color: lerp_color(ca, cb, t),
            width,
            miter_limit: lerp(la.miter_limit, lb.miter_limit, t),
            ..near.line.clone()
        },
        fill: lerp_fill(&a.fill, &b.fill, t),
        fill_rule: near.fill_rule,
        background: Background {
            color: lerp_color(a.background.color, b.background.color, t),
            opaque: near.background.opaque,
        },
    }
}

/// The intermediate symbols of a blend from `a` to `b`, in page coordinates.
pub fn intermediates(a: &Symbol, b: &Symbol, steps: u32, reverse_points: bool) -> Result<Vec<Symbol>, BlendError> {
    blendable(a)?;
    blendable(b)?;
    let pairs = match_outlines(subpaths(a), subpaths(b), reverse_points);
    let n = steps.clamp(1, 100);
    Ok((1..=n)
        .map(|k| {
            let t = k as f64 / (n + 1) as f64;
            let path = lerp_path(&pairs, t);
            Symbol {
                id: None,
                name: None,
                transform: Affine::IDENTITY,
                style: lerp_style(&a.style, &b.style, t),
                kind: SymbolKind::Curve(Curve { path, nodes: vec![], connected: false, chain: false }),
            }
        })
        .collect())
}

/// Change > Blend on the selection. The two symbols and the steps between them
/// become one blend group, which takes the place of the upper symbol.
pub fn blend(doc: &mut Document, sel: &[usize], steps: u32, reverse_points: bool) -> Result<Selection, BlendError> {
    let [i, j] = sel else { return Err(BlendError::NeedTwo) };
    let (lo, hi) = (*i.min(j), *i.max(j));
    let mids = intermediates(&doc.symbols[lo], &doc.symbols[hi], steps, reverse_points)?;
    let b = doc.symbols.remove(hi);
    let a = doc.symbols.remove(lo);
    let mut children = vec![a];
    children.extend(mids);
    children.push(b);
    let group = Symbol::new(SymbolKind::Group(Group {
        children,
        blend: Some(Blend { steps: steps.clamp(1, 100), reverse_points }),
    }));
    let pos = hi - 1;
    doc.symbols.insert(pos, group);
    Ok(vec![pos])
}

/// Bounding box helper for tests and callers.
pub fn path_bounds(s: &Symbol) -> Option<kurbo::Rect> {
    s.kind.outline().map(|o| (s.transform * o).bounding_box())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Rect;

    fn rect(r: Rect, c: Color) -> Symbol {
        let mut s = Symbol::new(SymbolKind::Rect { rect: r, rx: 0.0, ry: 0.0 });
        s.style.fill = Fill::Solid(c);
        s
    }

    fn close(a: Rect, b: Rect) -> bool {
        (a.x0 - b.x0).abs() < 1e-6
            && (a.y0 - b.y0).abs() < 1e-6
            && (a.x1 - b.x1).abs() < 1e-6
            && (a.y1 - b.y1).abs() < 1e-6
    }

    #[test]
    fn square_to_bigger_square() {
        let a = rect(Rect::new(0.0, 0.0, 10.0, 10.0), Color::rgb(0, 0, 0));
        let b = rect(Rect::new(100.0, 0.0, 130.0, 30.0), Color::rgb(200, 100, 0));
        let mids = intermediates(&a, &b, 3, false).unwrap();
        assert_eq!(mids.len(), 3);
        // Step 2 of 3 is halfway.
        assert!(close(path_bounds(&mids[1]).unwrap(), Rect::new(50.0, 0.0, 70.0, 20.0)), "{:?}", path_bounds(&mids[1]));
        assert_eq!(mids[1].style.fill, Fill::Solid(Color::rgb(100, 50, 0)));
        assert!(mids.iter().all(|m| m.kind.is_closed()));
    }

    #[test]
    fn different_point_counts_and_transforms() {
        let tri = Symbol::new(SymbolKind::Polyline {
            points: vec![Point::new(0.0, 0.0), Point::new(20.0, 0.0), Point::new(10.0, 20.0)],
            closed: true,
        })
        .with_transform(Affine::translate((0.0, 100.0)));
        let ell = Symbol::new(SymbolKind::Ellipse { center: Point::new(200.0, 110.0), rx: 10.0, ry: 10.0 });
        let mids = intermediates(&tri, &ell, 1, false).unwrap();
        let b = path_bounds(&mids[0]).unwrap();
        // Halfway between the triangle (x 0..20) and circle (x 190..210), in page coordinates.
        assert!((b.center().x - 105.0).abs() < 3.0 && (b.center().y - 110.0).abs() < 3.0, "{b:?}");
    }

    #[test]
    fn far_apart_shapes_dont_twist() {
        let sq = rect(Rect::new(0.0, 0.0, 20.0, 20.0), Color::BLACK);
        let mut circle = Symbol::new(SymbolKind::Ellipse { center: Point::new(400.0, 10.0), rx: 60.0, ry: 60.0 });
        circle.style.fill = Fill::Solid(Color::WHITE);
        for m in intermediates(&sq, &circle, 10, false).unwrap() {
            let SymbolKind::Curve(c) = &m.kind else { panic!() };
            // A twisted blend folds over itself: its area collapses well below the
            // area of its bounding box.
            let area = c.path.area().abs();
            let b = c.path.bounding_box();
            assert!(area > 0.6 * b.area(), "area {area} vs box {}", b.area());
        }
    }

    #[test]
    fn open_to_closed_and_reverse() {
        let line = Symbol::new(SymbolKind::Line { p0: Point::new(0.0, 0.0), p1: Point::new(100.0, 0.0) });
        let line2 = Symbol::new(SymbolKind::Line { p0: Point::new(0.0, 50.0), p1: Point::new(100.0, 50.0) });
        let straight = intermediates(&line, &line2, 1, false).unwrap();
        assert!(close(path_bounds(&straight[0]).unwrap(), Rect::new(0.0, 25.0, 100.0, 25.0)));
        // Reversed, the ends cross over: the middle step collapses to a point.
        let crossed = intermediates(&line, &line2, 1, true).unwrap();
        let cb = path_bounds(&crossed[0]).unwrap();
        assert!(cb.width() < 1e-6, "{cb:?}");
        let rect = rect(Rect::new(0.0, 100.0, 50.0, 150.0), Color::BLACK);
        assert!(!intermediates(&line, &rect, 2, false).unwrap()[0].kind.is_closed());
    }

    #[test]
    fn styles_blend_and_none_fades() {
        let mut a = rect(Rect::new(0.0, 0.0, 10.0, 10.0), Color::rgb(255, 0, 0));
        let mut b = rect(Rect::new(20.0, 0.0, 30.0, 10.0), Color::rgb(0, 0, 255));
        a.style.line.width = LineWidth::Width(2.0);
        b.style.line.width = LineWidth::Width(10.0);
        b.style.fill = Fill::None;
        let m = &intermediates(&a, &b, 1, false).unwrap()[0];
        assert_eq!(m.style.line.width, LineWidth::Width(6.0));
        assert_eq!(m.style.fill, Fill::Solid(Color::rgba(255, 0, 0, 128)));
    }

    #[test]
    fn blend_command_makes_a_group() {
        let mut doc = Document::default();
        doc.symbols.push(rect(Rect::new(0.0, 0.0, 10.0, 10.0), Color::BLACK));
        doc.symbols.push(Symbol::new(SymbolKind::Text(Text::new(Point::ORIGIN, "x"))));
        doc.symbols.push(rect(Rect::new(50.0, 0.0, 60.0, 10.0), Color::WHITE));
        assert!(matches!(blend(&mut doc, &[0, 1], 3, false), Err(BlendError::NotBlendable(_))));
        assert_eq!(blend(&mut doc, &[0], 3, false), Err(BlendError::NeedTwo));
        let sel = blend(&mut doc, &[0, 2], 4, true).unwrap();
        assert_eq!(sel, vec![1]);
        assert_eq!(doc.symbols.len(), 2);
        let SymbolKind::Group(g) = &doc.symbols[1].kind else { panic!() };
        assert_eq!(g.children.len(), 6);
        assert_eq!(g.blend, Some(Blend { steps: 4, reverse_points: true }));
    }
}
