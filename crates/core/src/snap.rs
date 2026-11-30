//! Snapping, an addition to Draw 3 modelled on TraceDraw's Options > Snapping:
//! points on other symbols (nodes, intersections, midpoints, quadrants, tangents,
//! perpendiculars, edges, centres, text baselines), the page, the grid and whole
//! pixels.
//!
//! A [`Snapper`] is built once per drag from everything that can be snapped to,
//! then [`Snapper::find`] is asked about each pointer position.

use crate::model::*;
use crate::Document;
use kurbo::{Affine, BezPath, Line, ParamCurve, PathEl, Point, Rect, Vec2};

/// Which kinds of point on other symbols can be snapped to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapModes {
    pub node: bool,
    pub intersection: bool,
    pub midpoint: bool,
    pub quadrant: bool,
    pub tangent: bool,
    pub perpendicular: bool,
    pub edge: bool,
    pub center: bool,
    pub text_baseline: bool,
}

impl SnapModes {
    pub const ALL: SnapModes = SnapModes {
        node: true,
        intersection: true,
        midpoint: true,
        quadrant: true,
        tangent: true,
        perpendicular: true,
        edge: true,
        center: true,
        text_baseline: true,
    };
    pub const NONE: SnapModes = SnapModes {
        node: false,
        intersection: false,
        midpoint: false,
        quadrant: false,
        tangent: false,
        perpendicular: false,
        edge: false,
        center: false,
        text_baseline: false,
    };

    pub fn get(&self, k: SnapKind) -> bool {
        match k {
            SnapKind::Node => self.node,
            SnapKind::Intersection => self.intersection,
            SnapKind::Midpoint => self.midpoint,
            SnapKind::Quadrant => self.quadrant,
            SnapKind::Tangent => self.tangent,
            SnapKind::Perpendicular => self.perpendicular,
            SnapKind::Edge => self.edge,
            SnapKind::Center => self.center,
            SnapKind::TextBaseline => self.text_baseline,
            SnapKind::Grid | SnapKind::Pixel => true,
        }
    }

    pub fn set(&mut self, k: SnapKind, on: bool) {
        match k {
            SnapKind::Node => self.node = on,
            SnapKind::Intersection => self.intersection = on,
            SnapKind::Midpoint => self.midpoint = on,
            SnapKind::Quadrant => self.quadrant = on,
            SnapKind::Tangent => self.tangent = on,
            SnapKind::Perpendicular => self.perpendicular = on,
            SnapKind::Edge => self.edge = on,
            SnapKind::Center => self.center = on,
            SnapKind::TextBaseline => self.text_baseline = on,
            SnapKind::Grid | SnapKind::Pixel => {}
        }
    }
}

/// Snapping settings (app-wide; snapping to the grid is a document setting, see
/// [`Rulers`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapOptions {
    /// Snap to points on other symbols (Alt+Z).
    pub objects: bool,
    /// Snap to the page's corners, edges, centre and margins.
    pub page: bool,
    /// Snapping radius in screen pixels.
    pub radius: f64,
    /// Snap to whole px (1/96 inch) when nothing else applies.
    pub pixels: bool,
    /// Mark the point snapped to, and (`tip`) name it.
    pub marks: bool,
    pub tip: bool,
    pub modes: SnapModes,
}

impl Default for SnapOptions {
    fn default() -> Self {
        SnapOptions {
            objects: false,
            page: true,
            radius: 10.0,
            pixels: false,
            marks: true,
            tip: true,
            modes: SnapModes::ALL,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapKind {
    Node,
    Intersection,
    Midpoint,
    Quadrant,
    Tangent,
    Perpendicular,
    Edge,
    Center,
    TextBaseline,
    Grid,
    Pixel,
}

impl SnapKind {
    /// The kinds offered in the Modes list, in TraceDraw's order.
    pub const MODES: [SnapKind; 9] = [
        SnapKind::Node,
        SnapKind::Intersection,
        SnapKind::Midpoint,
        SnapKind::Quadrant,
        SnapKind::Tangent,
        SnapKind::Perpendicular,
        SnapKind::Edge,
        SnapKind::Center,
        SnapKind::TextBaseline,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SnapKind::Node => "Node",
            SnapKind::Intersection => "Intersection",
            SnapKind::Midpoint => "Midpoint",
            SnapKind::Quadrant => "Quadrant",
            SnapKind::Tangent => "Tangent",
            SnapKind::Perpendicular => "Perpendicular",
            SnapKind::Edge => "Edge",
            SnapKind::Center => "Centre",
            SnapKind::TextBaseline => "Text baseline",
            SnapKind::Grid => "Grid",
            SnapKind::Pixel => "Pixel",
        }
    }
}

/// A point snapped to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snap {
    pub point: Point,
    pub kind: SnapKind,
    /// What it is on, for the screen tip: "Rectangle", "page", "margin"...
    pub on: &'static str,
}

impl Snap {
    pub fn tip(&self) -> String {
        format!("{} of {}", self.kind.label(), self.on)
    }
}

/// A flattened outline: straight pieces, with whether each piece comes from a curve.
#[derive(Clone, Debug)]
struct Chain {
    pts: Vec<Point>,
    curved: Vec<bool>,
    closed: bool,
    on: &'static str,
}

/// Everything that can be snapped to, gathered once per drag.
#[derive(Clone, Debug)]
pub struct Snapper {
    opts: SnapOptions,
    points: Vec<Snap>,
    chains: Vec<Chain>,
    baselines: Vec<(Line, &'static str)>,
}

const FLATTEN: f64 = 0.05;
/// Limit on outline pieces near the pointer considered for intersections.
const MAX_NEAR: usize = 600;

impl Snapper {
    /// Snap targets in `doc` except the top-level symbols in `exclude` (what is
    /// being moved or reshaped).
    pub fn new(doc: &Document, exclude: &[usize], opts: SnapOptions) -> Self {
        let mut s = Snapper { opts, points: Vec::new(), chains: Vec::new(), baselines: Vec::new() };
        if opts.objects {
            for (i, sym) in doc.symbols.iter().enumerate() {
                if !exclude.contains(&i) {
                    s.add_symbol(sym, Affine::IDENTITY);
                }
            }
        }
        if opts.page {
            s.add_page(&doc.page);
        }
        s
    }

    /// Snap points of the given symbols only (the selection's own points, which a
    /// move carries along).
    pub fn of(doc: &Document, include: &[usize], modes: SnapModes) -> Self {
        let opts = SnapOptions { objects: true, page: false, modes, ..SnapOptions::default() };
        let mut s = Snapper { opts, points: Vec::new(), chains: Vec::new(), baselines: Vec::new() };
        for &i in include {
            if let Some(sym) = doc.symbols.get(i) {
                s.add_symbol(sym, Affine::IDENTITY);
            }
        }
        s
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty() && self.chains.is_empty() && self.baselines.is_empty()
    }

    fn push(&mut self, point: Point, kind: SnapKind, on: &'static str) {
        if self.opts.modes.get(kind) && point.is_finite() {
            self.points.push(Snap { point, kind, on });
        }
    }

    fn add_symbol(&mut self, sym: &Symbol, parent: Affine) {
        let t = parent * sym.transform;
        let on = sym.kind.kind_name();
        if let Some(b) = sym.bounds(parent) {
            self.push(b.center(), SnapKind::Center, on);
        }
        match &sym.kind {
            SymbolKind::Group(g) => {
                for c in &g.children {
                    self.add_symbol(c, t);
                }
                return;
            }
            SymbolKind::Text(text) => {
                if text.path.is_none() {
                    let b = text.bounds();
                    let n = text.visual_lines().len().max(1);
                    for i in 0..n {
                        let y = text.origin.y + i as f64 * text.line_height();
                        let (a, e) = (t * Point::new(b.x0, y), t * Point::new(b.x1, y));
                        self.push(a, SnapKind::TextBaseline, on);
                        self.push(e, SnapKind::TextBaseline, on);
                        if self.opts.modes.text_baseline {
                            self.baselines.push((Line::new(a, e), on));
                        }
                    }
                }
                return;
            }
            _ => {}
        }
        let Some(path) = sym.kind.outline() else { return };
        let path = t * path;
        match &sym.kind {
            SymbolKind::Ellipse { center, rx, ry } => {
                for (dx, dy) in [(*rx, 0.0), (0.0, *ry), (-*rx, 0.0), (0.0, -*ry)] {
                    self.push(t * (*center + Vec2::new(dx, dy)), SnapKind::Quadrant, on);
                }
                self.push(t * *center, SnapKind::Center, on);
            }
            SymbolKind::Pie(a) | SymbolKind::Arc(a) => {
                let pie = matches!(sym.kind, SymbolKind::Pie(_));
                let (s, e) = (a.start_point(), a.end_point());
                self.push(t * s, SnapKind::Node, on);
                self.push(t * e, SnapKind::Node, on);
                self.push(t * a.point_at(a.start_angle + a.sweep_angle / 2.0), SnapKind::Midpoint, on);
                if pie {
                    self.push(t * a.center, SnapKind::Node, on);
                    self.push(t * a.center.midpoint(s), SnapKind::Midpoint, on);
                    self.push(t * a.center.midpoint(e), SnapKind::Midpoint, on);
                }
                for q in [0.0, 90.0, 180.0, 270.0] {
                    if angle_in_sweep(q, a.start_angle, a.sweep_angle) {
                        self.push(t * a.point_at(q), SnapKind::Quadrant, on);
                    }
                }
            }
            _ => {
                for seg in path.segments() {
                    self.push(seg.start(), SnapKind::Node, on);
                    self.push(seg.end(), SnapKind::Node, on);
                    self.push(seg.eval(0.5), SnapKind::Midpoint, on);
                }
            }
        }
        self.add_path(&path, on);
    }

    fn add_page(&mut self, page: &Page) {
        let r = page.rect();
        let m = page.margins;
        let inner = Rect::new(m.left, m.top, page.width - m.right, page.height - m.bottom);
        let c = r.center();
        self.push(c, SnapKind::Center, "page");
        for (rect, on) in [(r, "page"), (inner, "margin")] {
            for p in [
                rect.origin(),
                Point::new(rect.x1, rect.y0),
                Point::new(rect.x1, rect.y1),
                Point::new(rect.x0, rect.y1),
            ] {
                self.push(p, SnapKind::Node, on);
            }
            for p in
                [Point::new(c.x, rect.y0), Point::new(rect.x1, c.y), Point::new(c.x, rect.y1), Point::new(rect.x0, c.y)]
            {
                self.push(p, SnapKind::Midpoint, on);
            }
            if inner.width() > 0.0 && inner.height() > 0.0 || on == "page" {
                let mut pts = vec![rect.origin(), Point::new(rect.x1, rect.y0), Point::new(rect.x1, rect.y1)];
                pts.push(Point::new(rect.x0, rect.y1));
                let n = pts.len();
                self.chains.push(Chain { pts, curved: vec![false; n], closed: true, on });
            }
        }
    }

    /// Flatten a path into chains, remembering which pieces came from curves.
    fn add_path(&mut self, path: &BezPath, on: &'static str) {
        let mut cur: Option<Chain> = None;
        let mut last = Point::ORIGIN;
        let finish = |c: Option<Chain>, chains: &mut Vec<Chain>| {
            if let Some(c) = c {
                if c.pts.len() >= 2 {
                    chains.push(c);
                }
            }
        };
        for el in path.elements() {
            match *el {
                PathEl::MoveTo(p) => {
                    finish(cur.take(), &mut self.chains);
                    cur = Some(Chain { pts: vec![p], curved: Vec::new(), closed: false, on });
                    last = p;
                }
                PathEl::LineTo(p) => {
                    let c = cur.get_or_insert_with(|| Chain { pts: vec![last], curved: vec![], closed: false, on });
                    c.pts.push(p);
                    c.curved.push(false);
                    last = p;
                }
                PathEl::QuadTo(..) | PathEl::CurveTo(..) => {
                    let c = cur.get_or_insert_with(|| Chain { pts: vec![last], curved: vec![], closed: false, on });
                    let one = [PathEl::MoveTo(last), *el];
                    kurbo::flatten(one, FLATTEN, |e| {
                        if let PathEl::LineTo(p) = e {
                            c.pts.push(p);
                            c.curved.push(true);
                        }
                    });
                    last = match *el {
                        PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => p,
                        _ => last,
                    };
                }
                PathEl::ClosePath => {
                    if let Some(c) = &mut cur {
                        let first = c.pts[0];
                        if (first - last).hypot() < 1e-9 && c.pts.len() > 2 {
                            // Already back at the start: the last piece becomes the
                            // closing one, so drop the duplicate point.
                            c.pts.pop();
                        } else {
                            c.curved.push(false);
                        }
                        c.closed = true;
                        last = first;
                    }
                    finish(cur.take(), &mut self.chains);
                }
            }
        }
        finish(cur, &mut self.chains);
    }

    /// Pieces of every chain whose bounds come within `tol` of `p`:
    /// (chain, piece index, start, end).
    fn near(&self, p: Point, tol: f64) -> Vec<(usize, usize, Point, Point)> {
        let mut out = Vec::new();
        for (ci, c) in self.chains.iter().enumerate() {
            let n = c.pts.len();
            let pieces = if c.closed { n } else { n - 1 };
            for k in 0..pieces {
                let (a, b) = (c.pts[k], c.pts[(k + 1) % n]);
                if p.x >= a.x.min(b.x) - tol
                    && p.x <= a.x.max(b.x) + tol
                    && p.y >= a.y.min(b.y) - tol
                    && p.y <= a.y.max(b.y) + tol
                {
                    out.push((ci, k, a, b));
                    if out.len() >= MAX_NEAR {
                        return out;
                    }
                }
            }
        }
        out
    }

    /// The best snap within `tol` (page px) of `p`. `from` is where the line or
    /// shape being drawn starts, for tangents and perpendiculars.
    pub fn find(&self, p: Point, from: Option<Point>, tol: f64) -> Option<Snap> {
        let m = self.opts.modes;
        let mut best: Option<(f64, Snap)> = None;
        let offer = |s: Snap, best: &mut Option<(f64, Snap)>| {
            let d = (s.point - p).hypot();
            if d <= tol && best.as_ref().is_none_or(|(bd, _)| d < *bd) {
                *best = Some((d, s));
            }
        };
        for s in &self.points {
            offer(*s, &mut best);
        }
        let near = self.near(p, tol);
        if m.intersection {
            for (i, &(ci, ki, a, b)) in near.iter().enumerate() {
                for &(cj, kj, c, d) in &near[i + 1..] {
                    if ci == cj && self.adjacent(ci, ki, kj) {
                        continue;
                    }
                    if let Some(x) = segment_intersection(a, b, c, d) {
                        offer(Snap { point: x, kind: SnapKind::Intersection, on: self.chains[ci].on }, &mut best);
                    }
                }
            }
        }
        if let Some(s) = from {
            if m.perpendicular {
                for &(ci, _, a, b) in &near {
                    let ab = b - a;
                    let len2 = ab.hypot2();
                    if len2 < 1e-12 {
                        continue;
                    }
                    let t = (s - a).dot(ab) / len2;
                    if (0.0..=1.0).contains(&t) {
                        let foot = a + ab * t;
                        if (foot - s).hypot() > 1e-6 {
                            offer(
                                Snap { point: foot, kind: SnapKind::Perpendicular, on: self.chains[ci].on },
                                &mut best,
                            );
                        }
                    }
                }
            }
            if m.tangent {
                for &(ci, k, a, b) in &near {
                    let c = &self.chains[ci];
                    let n = c.pts.len();
                    // Vertex `a` joins the previous piece to this one.
                    let prev = if k > 0 {
                        Some(k - 1)
                    } else if c.closed {
                        Some(c.curved.len() - 1)
                    } else {
                        None
                    };
                    let Some(pk) = prev else { continue };
                    if !(c.curved[k] && c.curved.get(pk).copied().unwrap_or(false)) {
                        continue;
                    }
                    let pa = c.pts[pk % n];
                    let (d0, d1) = (a - pa, b - a);
                    let (g0, g1) = (d0.cross(a - s), d1.cross(a - s));
                    if g0 * g1 <= 0.0 && (a - s).hypot() > 1e-6 && !(g0 == 0.0 && g1 == 0.0) {
                        // The direction turns through the line from `s` somewhere
                        // between the two pieces' midpoints: interpolate.
                        let (m0, m1) = (pa.midpoint(a), a.midpoint(b));
                        let (h0, h1) = (d0.cross(m0 - s), d1.cross(m1 - s));
                        let k = if (h0 - h1).abs() > 1e-12 { (h0 / (h0 - h1)).clamp(0.0, 1.0) } else { 0.5 };
                        let point = m0.lerp(m1, k);
                        offer(Snap { point, kind: SnapKind::Tangent, on: c.on }, &mut best);
                    }
                }
            }
        }
        if best.is_some() {
            return best.map(|(_, s)| s);
        }
        // Lines last: only if no point is in reach.
        for (l, on) in &self.baselines {
            let q = nearest_on_segment(p, l.p0, l.p1);
            offer(Snap { point: q, kind: SnapKind::TextBaseline, on }, &mut best);
        }
        if best.is_none() && m.edge {
            for &(ci, _, a, b) in &near {
                let q = nearest_on_segment(p, a, b);
                offer(Snap { point: q, kind: SnapKind::Edge, on: self.chains[ci].on }, &mut best);
            }
        }
        best.map(|(_, s)| s)
    }

    fn adjacent(&self, ci: usize, a: usize, b: usize) -> bool {
        let c = &self.chains[ci];
        let pieces = if c.closed { c.pts.len() } else { c.pts.len() - 1 };
        a.abs_diff(b) <= 1 || (c.closed && (a == 0 && b == pieces - 1 || b == 0 && a == pieces - 1))
    }
}

fn angle_in_sweep(q: f64, start: f64, sweep: f64) -> bool {
    if sweep >= 0.0 {
        (q - start).rem_euclid(360.0) <= sweep + 1e-9
    } else {
        (start - q).rem_euclid(360.0) <= -sweep + 1e-9
    }
}

fn nearest_on_segment(p: Point, a: Point, b: Point) -> Point {
    let ab = b - a;
    let len2 = ab.hypot2();
    if len2 < 1e-12 {
        return a;
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    a + ab * t
}

fn segment_intersection(a: Point, b: Point, c: Point, d: Point) -> Option<Point> {
    let r = b - a;
    let s = d - c;
    let den = r.cross(s);
    if den.abs() < 1e-12 {
        return None;
    }
    let t = (c - a).cross(s) / den;
    let u = (c - a).cross(r) / den;
    if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
        Some(a + r * t)
    } else {
        None
    }
}

/// Where a point lands after snapping, and what (if anything) it snapped to.
/// Order: points on symbols and the page (within `tol`), then the grid (each axis,
/// always), then whole pixels.
pub fn snap_point(
    snapper: Option<&Snapper>,
    p: Point,
    from: Option<Point>,
    tol: f64,
    grid: Option<f64>,
    pixels: bool,
) -> (Point, Option<Snap>) {
    if let Some(s) = snapper.and_then(|s| s.find(p, from, tol)) {
        return (s.point, Some(s));
    }
    let (x, y) = snap_axes(p, (true, true), grid, pixels);
    (Point::new(x, y), None)
}

/// Grid or pixel snapping on the axes selected by `which`.
pub fn snap_axes(p: Point, which: (bool, bool), grid: Option<f64>, pixels: bool) -> (f64, f64) {
    let step = grid.filter(|g| *g > 0.0).or(if pixels { Some(1.0) } else { None });
    let r = |v: f64, on: bool| match step {
        Some(s) if on => (v / s).round() * s,
        _ => v,
    };
    (r(p.x, which.0), r(p.y, which.1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Symbol;

    fn doc(symbols: Vec<Symbol>) -> Document {
        let mut d = Document::new();
        d.symbols = symbols;
        d
    }

    fn objects_only() -> SnapOptions {
        SnapOptions { objects: true, page: false, ..SnapOptions::default() }
    }

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Symbol {
        Symbol::new(SymbolKind::Rect { rect: Rect::new(x0, y0, x1, y1), rx: 0.0, ry: 0.0 })
    }

    #[test]
    fn nodes_midpoints_and_centres() {
        let d = doc(vec![rect(100.0, 100.0, 200.0, 160.0)]);
        let s = Snapper::new(&d, &[], objects_only());
        let n = s.find(Point::new(203.0, 97.0), None, 10.0).unwrap();
        assert_eq!((n.point, n.kind), (Point::new(200.0, 100.0), SnapKind::Node));
        let m = s.find(Point::new(152.0, 103.0), None, 10.0).unwrap();
        assert_eq!((m.point, m.kind), (Point::new(150.0, 100.0), SnapKind::Midpoint));
        let c = s.find(Point::new(151.0, 131.0), None, 10.0).unwrap();
        assert_eq!((c.point, c.kind), (Point::new(150.0, 130.0), SnapKind::Center));
        assert_eq!(c.tip(), "Centre of Rectangle");
        // Along an edge, away from the points.
        let e = s.find(Point::new(125.0, 163.0), None, 10.0).unwrap();
        assert_eq!((e.point, e.kind), (Point::new(125.0, 160.0), SnapKind::Edge));
        assert!(s.find(Point::new(300.0, 300.0), None, 10.0).is_none());
    }

    #[test]
    fn excluded_symbols_are_ignored() {
        let d = doc(vec![rect(100.0, 100.0, 200.0, 160.0)]);
        let s = Snapper::new(&d, &[0], objects_only());
        assert!(s.is_empty());
    }

    #[test]
    fn quadrants_and_intersections() {
        let e = Symbol::new(SymbolKind::Ellipse { center: Point::new(100.0, 100.0), rx: 50.0, ry: 30.0 });
        let l = Symbol::new(SymbolKind::Line { p0: Point::new(0.0, 0.0), p1: Point::new(300.0, 300.0) });
        let d = doc(vec![e, l]);
        let s = Snapper::new(&d, &[], objects_only());
        let q = s.find(Point::new(152.0, 98.0), None, 10.0).unwrap();
        assert_eq!(q.kind, SnapKind::Quadrant);
        assert!((q.point - Point::new(150.0, 100.0)).hypot() < 1e-9);
        // The line y = x meets the ellipse where (x-100)²/2500 + (x-100)²/900 = 1.
        let x = 100.0 + (1.0f64 / (1.0 / 2500.0 + 1.0 / 900.0)).sqrt();
        let i = s.find(Point::new(x + 3.0, x - 2.0), None, 10.0).unwrap();
        assert_eq!(i.kind, SnapKind::Intersection);
        assert!((i.point - Point::new(x, x)).hypot() < 0.2, "{:?}", i.point);
    }

    #[test]
    fn perpendicular_and_tangent_from_a_start_point() {
        let l = Symbol::new(SymbolKind::Line { p0: Point::new(0.0, 200.0), p1: Point::new(400.0, 200.0) });
        let c = Symbol::new(SymbolKind::Ellipse { center: Point::new(300.0, 100.0), rx: 40.0, ry: 40.0 });
        let d = doc(vec![l, c]);
        let mut o = objects_only();
        o.modes = SnapModes { perpendicular: true, tangent: true, ..SnapModes::NONE };
        let s = Snapper::new(&d, &[], o);
        let p = s.find(Point::new(97.0, 195.0), Some(Point::new(100.0, 50.0)), 10.0).unwrap();
        assert_eq!((p.point, p.kind), (Point::new(100.0, 200.0), SnapKind::Perpendicular));
        // From a point left of the circle, the tangent points are where a line from
        // it just grazes the circle.
        let from = Point::new(200.0, 100.0);
        let dist = 100.0f64;
        let ang = (40.0 / dist).asin();
        // Upper tangent point: rotate the centre direction by 90° - ang about the centre.
        let back = std::f64::consts::PI - (std::f64::consts::FRAC_PI_2 - ang);
        let tp = Point::new(300.0 + 40.0 * back.cos(), 100.0 - 40.0 * back.sin());
        let t = s.find(tp + Vec2::new(2.0, -2.0), Some(from), 8.0).unwrap();
        assert_eq!(t.kind, SnapKind::Tangent);
        assert!((t.point - tp).hypot() < 0.5, "{:?} vs {:?}", t.point, tp);
    }

    #[test]
    fn page_points_and_grid() {
        let d = doc(vec![]);
        let s = Snapper::new(&d, &[], SnapOptions::default());
        let c = d.page.rect().center();
        let h = s.find(c + Vec2::new(4.0, -3.0), None, 10.0).unwrap();
        assert_eq!((h.point, h.kind, h.on), (c, SnapKind::Center, "page"));
        let (p, hit) = snap_point(Some(&s), Point::new(301.0, 402.0), None, 10.0, Some(20.0), false);
        assert_eq!((p, hit), (Point::new(300.0, 400.0), None));
        let (p, _) = snap_point(None, Point::new(301.4, 402.6), None, 10.0, None, true);
        assert_eq!(p, Point::new(301.0, 403.0));
    }

    #[test]
    fn text_baseline() {
        let mut t = Text::new(Point::new(100.0, 300.0), "Hello");
        t.font.size = 20.0;
        let d = doc(vec![Symbol::new(SymbolKind::Text(t))]);
        let mut o = objects_only();
        o.modes = SnapModes { text_baseline: true, ..SnapModes::NONE };
        let s = Snapper::new(&d, &[], o);
        let a = s.find(Point::new(98.0, 303.0), None, 10.0).unwrap();
        assert_eq!((a.point, a.kind), (Point::new(100.0, 300.0), SnapKind::TextBaseline));
        let mid = s.find(Point::new(120.0, 304.0), None, 10.0).unwrap();
        assert_eq!(mid.point, Point::new(120.0, 300.0));
    }
}
