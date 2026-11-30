//! Alignment guides, an addition to Draw 3 modelled on TraceDraw's Options >
//! Alignment Guides: while moving, drawing or resizing, edges and centres line up
//! with other symbols and the page, gaps match, and sizes match. Each match
//! nudges the pointer the last few pixels and shows a guide.

use crate::model::*;
use crate::Document;
use kurbo::{Affine, Point, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuideOptions {
    /// Show alignment guides while moving, drawing and resizing.
    pub show: bool,
    /// Line up each selected symbol (true), or the selection as one (false).
    pub each: bool,
    pub edges: bool,
    pub centres: bool,
    /// The page's edges, centre and margins.
    pub page: bool,
    /// Equal spacing between symbols.
    pub spacing: bool,
    /// Equal widths and heights while drawing and resizing.
    pub sizes: bool,
    /// Extra guides `outside` px beyond symbols' edges and `inside` px within
    /// symbols' and the page's edges.
    pub margins: bool,
    pub outside: f64,
    pub inside: f64,
}

impl Default for GuideOptions {
    fn default() -> Self {
        GuideOptions {
            show: true,
            each: false,
            edges: true,
            centres: true,
            page: true,
            spacing: true,
            sizes: true,
            margins: false,
            outside: 0.5 * PX_PER_CM,
            inside: 0.5 * PX_PER_CM,
        }
    }
}

/// Something to draw, in page coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    /// An alignment line.
    Line(Point, Point),
    /// An equal gap: from one symbol's edge to the next, along a row or column.
    Gap(Point, Point),
    /// An equal width (along a top edge) or height (along a left edge).
    Size(Point, Point),
}

/// The result of one fit: how far to nudge on each axis, and what to show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fit {
    pub dx: Option<f64>,
    pub dy: Option<f64>,
    pub marks: Vec<Mark>,
}

/// A line to align to: at `v` on one axis, running from `lo` to `hi` on the other.
#[derive(Clone, Copy, Debug)]
struct Target {
    v: f64,
    lo: f64,
    hi: f64,
    centre: bool,
}

/// Targets gathered once per drag.
#[derive(Clone, Debug)]
pub struct Guides {
    opts: GuideOptions,
    xs: Vec<Target>,
    ys: Vec<Target>,
    boxes: Vec<Rect>,
}

/// Extract (lo, mid, hi) along an axis and (lo, hi) across it.
fn along(b: Rect, horiz: bool) -> (f64, f64, f64) {
    if horiz {
        (b.x0, (b.x0 + b.x1) / 2.0, b.x1)
    } else {
        (b.y0, (b.y0 + b.y1) / 2.0, b.y1)
    }
}

fn across(b: Rect, horiz: bool) -> (f64, f64) {
    if horiz {
        (b.y0, b.y1)
    } else {
        (b.x0, b.x1)
    }
}

/// A point `a` along the axis and `c` across it.
fn pt(horiz: bool, a: f64, c: f64) -> Point {
    if horiz {
        Point::new(a, c)
    } else {
        Point::new(c, a)
    }
}

fn shift(b: Rect, horiz: bool, d: f64) -> Rect {
    if horiz {
        b + kurbo::Vec2::new(d, 0.0)
    } else {
        b + kurbo::Vec2::new(0.0, d)
    }
}

impl Guides {
    /// Targets from every top-level symbol except those in `exclude`.
    pub fn new(doc: &Document, exclude: &[usize], opts: GuideOptions) -> Self {
        let mut g = Guides { opts, xs: Vec::new(), ys: Vec::new(), boxes: Vec::new() };
        for (i, s) in doc.symbols.iter().enumerate() {
            if exclude.contains(&i) {
                continue;
            }
            if let Some(b) = s.bounds(Affine::IDENTITY) {
                g.boxes.push(b);
                g.add_box(b);
            }
        }
        if opts.page {
            g.add_page(&doc.page);
        }
        g
    }

    fn target(&mut self, horiz: bool, v: f64, lo: f64, hi: f64, centre: bool) {
        let t = Target { v, lo, hi, centre };
        if horiz {
            self.xs.push(t)
        } else {
            self.ys.push(t)
        }
    }

    fn add_box(&mut self, b: Rect) {
        let o = self.opts;
        for horiz in [true, false] {
            let (lo, mid, hi) = along(b, horiz);
            let (clo, chi) = across(b, horiz);
            if o.edges {
                self.target(horiz, lo, clo, chi, false);
                self.target(horiz, hi, clo, chi, false);
            }
            if o.centres {
                self.target(horiz, mid, clo, chi, true);
            }
            if o.margins {
                for v in [lo - o.outside, hi + o.outside] {
                    self.target(horiz, v, clo, chi, false);
                }
                if o.inside > 0.0 && hi - lo > 2.0 * o.inside {
                    for v in [lo + o.inside, hi - o.inside] {
                        self.target(horiz, v, clo, chi, false);
                    }
                }
            }
        }
    }

    fn add_page(&mut self, page: &Page) {
        let o = self.opts;
        let m = page.margins;
        for horiz in [true, false] {
            let (len, cross) = if horiz { (page.width, page.height) } else { (page.height, page.width) };
            let (m0, m1) = if horiz { (m.left, m.right) } else { (m.top, m.bottom) };
            for v in [0.0, len, m0, len - m1] {
                self.target(horiz, v, 0.0, cross, false);
            }
            self.target(horiz, len / 2.0, 0.0, cross, true);
            if o.margins && o.inside > 0.0 {
                for v in [o.inside, len - o.inside] {
                    self.target(horiz, v, 0.0, cross, false);
                }
            }
        }
    }

    fn targets(&self, horiz: bool) -> &[Target] {
        if horiz {
            &self.xs
        } else {
            &self.ys
        }
    }

    /// Smallest nudge within `tol` that puts a moving feature (`feats`: low edge,
    /// centre, high edge) of one of `boxes` on a target. A `point` matches edges
    /// and centres alike; a box's edges match edges and its centre centres.
    fn best(&self, horiz: bool, boxes: &[Rect], feats: [bool; 3], point: bool, tol: f64) -> Option<f64> {
        let mut best: Option<f64> = None;
        for b in boxes {
            let (lo, mid, hi) = along(*b, horiz);
            for (k, v) in [lo, mid, hi].into_iter().enumerate() {
                if !feats[k] {
                    continue;
                }
                for t in self.targets(horiz) {
                    if !point && t.centre != (k == 1) {
                        continue;
                    }
                    let d = t.v - v;
                    if d.abs() <= tol && best.is_none_or(|bd| d.abs() < bd.abs()) {
                        best = Some(d);
                    }
                }
            }
        }
        best
    }

    /// Guide lines for features already on targets.
    fn lines(&self, horiz: bool, boxes: &[Rect], feats: [bool; 3], point: bool, out: &mut Vec<Mark>) {
        // One line per position, as long as everything on it.
        let mut found: Vec<(f64, f64, f64)> = Vec::new();
        for b in boxes {
            let (lo, mid, hi) = along(*b, horiz);
            let (clo, chi) = across(*b, horiz);
            for (k, v) in [lo, mid, hi].into_iter().enumerate() {
                if !feats[k] {
                    continue;
                }
                for t in self.targets(horiz) {
                    if (!point && t.centre != (k == 1)) || (t.v - v).abs() > 1e-6 {
                        continue;
                    }
                    let (a, z) = (t.lo.min(clo), t.hi.max(chi));
                    match found.iter_mut().find(|f| (f.0 - v).abs() < 1e-6) {
                        Some(f) => {
                            f.1 = f.1.min(a);
                            f.2 = f.2.max(z);
                        }
                        None => found.push((v, a, z)),
                    }
                }
            }
        }
        for (v, a, z) in found {
            out.push(Mark::Line(pt(horiz, v, a), pt(horiz, v, z)));
        }
    }

    /// Equal spacing for `b` along one axis: centred between its neighbours, or
    /// the same gap from a neighbour as between two other symbols.
    fn spacing(&self, b: Rect, horiz: bool, tol: f64) -> Option<(f64, Vec<Mark>)> {
        let (blo, bmid, bhi) = along(b, horiz);
        let (bclo, bchi) = across(b, horiz);
        let w = bhi - blo;
        let row: Vec<Rect> = self
            .boxes
            .iter()
            .copied()
            .filter(|o| {
                let (c0, c1) = across(*o, horiz);
                c0 < bchi && c1 > bclo
            })
            .collect();
        let left = row
            .iter()
            .filter(|o| along(**o, horiz).2 <= blo + tol && along(**o, horiz).1 < bmid)
            .max_by(|a, c| along(**a, horiz).2.total_cmp(&along(**c, horiz).2))
            .copied();
        let right = row
            .iter()
            .filter(|o| along(**o, horiz).0 >= bhi - tol && along(**o, horiz).1 > bmid)
            .min_by(|a, c| along(**a, horiz).0.total_cmp(&along(**c, horiz).0))
            .copied();
        let mut sorted = row.clone();
        sorted.sort_by(|a, c| along(*a, horiz).0.total_cmp(&along(*c, horiz).0));
        let gaps: Vec<(f64, Rect, Rect)> = sorted
            .windows(2)
            .filter_map(|p| {
                let g = along(p[1], horiz).0 - along(p[0], horiz).2;
                let (a0, a1) = across(p[0], horiz);
                let (c0, c1) = across(p[1], horiz);
                (g > 0.5 && a0 < c1 && a1 > c0).then_some((g, p[0], p[1]))
            })
            .collect();
        // Where a gap mark between two boxes goes across the axis.
        let mid_across = |x: Rect, y: Rect| {
            let (a0, a1) = across(x, horiz);
            let (c0, c1) = across(y, horiz);
            (a0.max(c0) + a1.min(c1)) / 2.0
        };
        let gap = |x: Rect, y: Rect, from: f64, to: f64| {
            let c = mid_across(x, y);
            Mark::Gap(pt(horiz, from, c), pt(horiz, to, c))
        };
        let mut best: Option<(f64, Vec<Mark>)> = None;
        let offer = |d: f64, marks: Vec<Mark>, best: &mut Option<(f64, Vec<Mark>)>| {
            if d.abs() <= tol && best.as_ref().is_none_or(|(bd, _)| d.abs() < bd.abs()) {
                *best = Some((d, marks));
            }
        };
        if let (Some(l), Some(r)) = (left, right) {
            let (lhi, rlo) = (along(l, horiz).2, along(r, horiz).0);
            let nlo = (lhi + rlo - w) / 2.0;
            if nlo >= lhi {
                let nb = shift(b, horiz, nlo - blo);
                offer(nlo - blo, vec![gap(l, nb, lhi, nlo), gap(nb, r, nlo + w, rlo)], &mut best);
            }
        }
        for (g, p, q) in &gaps {
            let existing = gap(*p, *q, along(*p, horiz).2, along(*q, horiz).0);
            if let Some(l) = left {
                let lhi = along(l, horiz).2;
                let nb = shift(b, horiz, lhi + g - blo);
                offer(lhi + g - blo, vec![gap(l, nb, lhi, lhi + g), existing], &mut best);
            }
            if let Some(r) = right {
                let rlo = along(r, horiz).0;
                let nb = shift(b, horiz, rlo - g - bhi);
                offer(rlo - g - bhi, vec![gap(nb, r, rlo - g, rlo), existing], &mut best);
            }
        }
        best
    }

    /// Equal size: another symbol's width (`horiz`) or height within `tol` of `len`.
    fn size(&self, len: f64, horiz: bool, tol: f64) -> Option<(f64, Vec<Mark>)> {
        if len < 1.0 {
            return None;
        }
        let ext = |b: &Rect| if horiz { b.width() } else { b.height() };
        let best = self
            .boxes
            .iter()
            .map(ext)
            .filter(|l| *l >= 1.0 && (l - len).abs() <= tol)
            .min_by(|a, b| (a - len).abs().total_cmp(&(b - len).abs()))?;
        let marks = self.boxes.iter().filter(|b| (ext(b) - best).abs() < 1e-6).map(|b| size_mark(*b, horiz)).collect();
        Some((best, marks))
    }

    /// Moving: `boxes` are the selected symbols' bounds where the pointer would put
    /// them. `dx`/`dy` nudge the whole selection.
    pub fn fit_move(&self, boxes: &[Rect], tol: f64) -> Fit {
        let mut fit = Fit::default();
        let Some(union) = boxes.iter().copied().reduce(|a, b| a.union(b)) else { return fit };
        if !self.opts.show {
            return fit;
        }
        let moving: Vec<Rect> = if self.opts.each { boxes.to_vec() } else { vec![union] };
        let all = [true, true, true];
        let mut spaced = [false, false];
        for (i, horiz) in [true, false].into_iter().enumerate() {
            let a = self.best(horiz, &moving, all, false, tol);
            let s = if self.opts.spacing { self.spacing(union, horiz, tol).map(|s| s.0) } else { None };
            let d = match (a, s) {
                (Some(a), Some(s)) if s.abs() < a.abs() => {
                    spaced[i] = true;
                    Some(s)
                }
                (None, Some(s)) => {
                    spaced[i] = true;
                    Some(s)
                }
                (a, _) => a,
            };
            if horiz {
                fit.dx = d
            } else {
                fit.dy = d
            }
        }
        let off = kurbo::Vec2::new(fit.dx.unwrap_or(0.0), fit.dy.unwrap_or(0.0));
        let moved: Vec<Rect> = moving.iter().map(|b| *b + off).collect();
        for (i, horiz) in [true, false].into_iter().enumerate() {
            self.lines(horiz, &moved, all, false, &mut fit.marks);
            if spaced[i] {
                if let Some((_, m)) = self.spacing(union + off, horiz, 1e-6) {
                    fit.marks.extend(m);
                }
            }
        }
        fit
    }

    /// Drawing: the pointer at `p`, with the shape started at `anchor` (if any).
    /// `dx`/`dy` nudge the pointer.
    pub fn fit_point(&self, p: Point, anchor: Option<Point>, tol: f64) -> Fit {
        let mut fit = Fit::default();
        if !self.opts.show {
            return fit;
        }
        let b = [Rect::from_points(p, p)];
        let mut sized = [None, None];
        for (i, horiz) in [true, false].into_iter().enumerate() {
            let mut d = self.best(horiz, &b, [true, false, false], true, tol);
            if d.is_none() && self.opts.sizes {
                if let Some(a) = anchor {
                    let (pv, av) = if horiz { (p.x, a.x) } else { (p.y, a.y) };
                    if let Some((len, _)) = self.size((pv - av).abs(), horiz, tol) {
                        let sign = if pv >= av { 1.0 } else { -1.0 };
                        d = Some(av + sign * len - pv);
                        sized[i] = Some(len);
                    }
                }
            }
            if horiz {
                fit.dx = d
            } else {
                fit.dy = d
            }
        }
        let q = p + kurbo::Vec2::new(fit.dx.unwrap_or(0.0), fit.dy.unwrap_or(0.0));
        let qb = [Rect::from_points(q, q)];
        for (i, horiz) in [true, false].into_iter().enumerate() {
            match (sized[i], anchor) {
                (Some(len), Some(a)) => {
                    if let Some((_, m)) = self.size(len, horiz, 1e-6) {
                        fit.marks.extend(m);
                    }
                    fit.marks.push(size_mark(Rect::from_points(a, q), horiz));
                }
                _ => self.lines(horiz, &qb, [true, false, false], true, &mut fit.marks),
            }
        }
        fit
    }

    /// Resizing (or drawing a box): `r` is the box where the pointer would put it;
    /// `mx`/`my` say which edge moves (`Some(true)`: the right/bottom one).
    /// `dx`/`dy` nudge the moving edges.
    pub fn fit_resize(&self, r: Rect, mx: Option<bool>, my: Option<bool>, tol: f64) -> Fit {
        let mut fit = Fit::default();
        if !self.opts.show {
            return fit;
        }
        let mut sized = [false, false];
        let mut feats = [[false; 3]; 2];
        for (i, (horiz, m)) in [(true, mx), (false, my)].into_iter().enumerate() {
            let Some(hi) = m else { continue };
            feats[i] = [!hi, false, hi];
            let mut d = self.best(horiz, &[r], feats[i], false, tol);
            if d.is_none() && self.opts.sizes {
                let (lo, _, h) = along(r, horiz);
                if let Some((len, _)) = self.size((h - lo).abs(), horiz, tol) {
                    let sign = if h >= lo { 1.0 } else { -1.0 };
                    d = Some(if hi { lo + sign * len - h } else { h - sign * len - lo });
                    sized[i] = true;
                }
            }
            if horiz {
                fit.dx = d
            } else {
                fit.dy = d
            }
        }
        let mut q = r;
        if let (Some(hi), Some(d)) = (mx, fit.dx) {
            if hi {
                q.x1 += d
            } else {
                q.x0 += d
            }
        }
        if let (Some(hi), Some(d)) = (my, fit.dy) {
            if hi {
                q.y1 += d
            } else {
                q.y0 += d
            }
        }
        for (i, horiz) in [true, false].into_iter().enumerate() {
            if sized[i] {
                let len = if horiz { q.width().abs() } else { q.height().abs() };
                if let Some((_, m)) = self.size(len, horiz, 1e-6) {
                    fit.marks.extend(m);
                }
                fit.marks.push(size_mark(q.abs(), horiz));
            } else if feats[i] != [false; 3] {
                self.lines(horiz, &[q], feats[i], false, &mut fit.marks);
            }
        }
        fit
    }
}

fn size_mark(b: Rect, horiz: bool) -> Mark {
    if horiz {
        Mark::Size(Point::new(b.x0, b.y0), Point::new(b.x1, b.y0))
    } else {
        Mark::Size(Point::new(b.x0, b.y0), Point::new(b.x0, b.y1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Symbol;

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Symbol {
        Symbol::new(SymbolKind::Rect { rect: Rect::new(x0, y0, x1, y1), rx: 0.0, ry: 0.0 })
    }

    fn doc(symbols: Vec<Symbol>) -> Document {
        let mut d = Document::new();
        d.symbols = symbols;
        d
    }

    fn no_page() -> GuideOptions {
        GuideOptions { page: false, ..GuideOptions::default() }
    }

    #[test]
    fn move_lines_up_edges_and_centres() {
        let d = doc(vec![rect(100.0, 100.0, 200.0, 150.0)]);
        let g = Guides::new(&d, &[], no_page());
        // A box whose left edge is 4 px right of the other's left edge.
        let f = g.fit_move(&[Rect::new(104.0, 300.0, 154.0, 340.0)], 8.0);
        assert_eq!(f.dx, Some(-4.0));
        assert_eq!(f.dy, None);
        assert!(f.marks.contains(&Mark::Line(Point::new(100.0, 100.0), Point::new(100.0, 340.0))));
        // Centre to centre.
        let f = g.fit_move(&[Rect::new(127.0, 300.0, 177.0, 340.0)], 8.0);
        assert_eq!(f.dx, Some(-2.0)); // centre 152 -> 150
    }

    #[test]
    fn page_centre() {
        let d = doc(vec![]);
        let g = Guides::new(&d, &[], GuideOptions::default());
        let c = d.page.rect().center();
        let f = g.fit_move(&[Rect::new(c.x - 47.0, 500.0, c.x + 53.0, 520.0)], 8.0);
        assert!((f.dx.unwrap() + 3.0).abs() < 1e-9);
        assert!(f.marks.iter().any(|m| matches!(m, Mark::Line(a, b) if a.y == 0.0 && b.y == d.page.height)));
    }

    #[test]
    fn equal_spacing_centres_between_neighbours() {
        let d = doc(vec![rect(0.0, 0.0, 100.0, 50.0), rect(300.0, 0.0, 400.0, 50.0)]);
        let o = GuideOptions { edges: false, centres: false, ..no_page() };
        let g = Guides::new(&d, &[], o);
        let f = g.fit_move(&[Rect::new(153.0, 10.0, 253.0, 40.0)], 8.0);
        assert_eq!(f.dx, Some(-3.0)); // gaps of 50 each side
        assert_eq!(f.marks.iter().filter(|m| matches!(m, Mark::Gap(..))).count(), 2);
    }

    #[test]
    fn equal_spacing_repeats_a_gap() {
        let d = doc(vec![rect(0.0, 0.0, 100.0, 50.0), rect(140.0, 0.0, 240.0, 50.0)]);
        let o = GuideOptions { edges: false, centres: false, ..no_page() };
        let g = Guides::new(&d, &[], o);
        let f = g.fit_move(&[Rect::new(283.0, 0.0, 383.0, 50.0)], 8.0);
        assert_eq!(f.dx, Some(-3.0)); // 40 px gap after the second box
    }

    #[test]
    fn equal_size_while_drawing_and_resizing() {
        let d = doc(vec![rect(0.0, 0.0, 120.0, 50.0)]);
        let o = GuideOptions { edges: false, centres: false, ..no_page() };
        let g = Guides::new(&d, &[], o);
        let f = g.fit_point(Point::new(317.0, 400.0), Some(Point::new(200.0, 300.0)), 8.0);
        assert_eq!(f.dx, Some(3.0)); // width 117 -> 120
        assert!(f.marks.iter().any(|m| matches!(m, Mark::Size(..))));
        let f = g.fit_resize(Rect::new(200.0, 300.0, 324.0, 352.0), Some(true), None, 8.0);
        assert_eq!(f.dx, Some(-4.0));
        assert_eq!(f.dy, None);
    }

    #[test]
    fn resize_moves_only_the_dragged_edge() {
        let d = doc(vec![rect(100.0, 100.0, 200.0, 150.0)]);
        let g = Guides::new(&d, &[], no_page());
        // Left edge dragged near 100; the right edge at 196 doesn't count.
        let f = g.fit_resize(Rect::new(103.0, 300.0, 196.0, 340.0), Some(false), None, 8.0);
        assert_eq!(f.dx, Some(-3.0));
    }

    #[test]
    fn margins_offset_and_hidden_guides() {
        let d = doc(vec![rect(100.0, 100.0, 200.0, 150.0)]);
        let o = GuideOptions { centres: false, margins: true, outside: 20.0, ..no_page() };
        let g = Guides::new(&d, &[], o);
        let f = g.fit_move(&[Rect::new(222.0, 300.0, 260.0, 340.0)], 8.0);
        assert_eq!(f.dx, Some(-2.0)); // 20 px right of the right edge
        let hidden = Guides::new(&d, &[], GuideOptions { show: false, ..o });
        assert_eq!(hidden.fit_move(&[Rect::new(222.0, 300.0, 260.0, 340.0)], 8.0), Fit::default());
    }
}
