//! Editing operations on a [`Document`]: hit testing, selection, Edit and Change
//! menu commands, creating symbols from mouse input, and undo.
//!
//! Selections are indices into `Document::symbols` (top-level symbols): as in Draw,
//! clicking a member of a group selects the whole group. Every function that
//! changes the symbol list returns the new selection so callers stay consistent.

use crate::model::*;
use kurbo::{Affine, BezPath, ParamCurveNearest, PathEl, Point, Rect, Shape, Vec2};

/// Sorted, de-duplicated indices into `Document::symbols`.
pub type Selection = Vec<usize>;

pub fn normalize(mut sel: Selection, len: usize) -> Selection {
    sel.retain(|i| *i < len);
    sel.sort_unstable();
    sel.dedup();
    sel
}

// ---- hit testing -------------------------------------------------------------------

/// The topmost top-level symbol at `p` (page px). `tol` is the pick distance in px.
pub fn hit_test(doc: &Document, p: Point, tol: f64) -> Option<usize> {
    (0..doc.symbols.len()).rev().find(|&i| symbol_hit(&doc.symbols[i], Affine::IDENTITY, p, tol))
}

/// Whether `p` touches the symbol: its outline (within `tol` plus half the line
/// width) or, for filled closed shapes, its inside. Unfilled shapes are picked by
/// their outline only, so you can click through them.
pub fn symbol_hit(s: &Symbol, parent: Affine, p: Point, tol: f64) -> bool {
    let t = parent * s.transform;
    match &s.kind {
        SymbolKind::Group(g) => g.children.iter().any(|c| symbol_hit(c, t, p, tol)),
        SymbolKind::Text(text) => {
            let local = t.inverse() * p;
            text.bounds().inflate(tol, tol).contains(local)
        }
        SymbolKind::Bitmap(b) => {
            let local = t.inverse() * p;
            b.rect.abs().inflate(tol, tol).contains(local)
        }
        kind => {
            let Some(outline) = kind.outline() else { return false };
            let path = t * outline;
            let half = match s.style.line.width {
                LineWidth::Hairline => 0.0,
                LineWidth::Width(w) => w / 2.0 * t.determinant().abs().sqrt(),
            };
            let reach = tol + half;
            if path.segments().any(|seg| seg.nearest(p, 1e-3).distance_sq <= reach * reach) {
                return true;
            }
            let filled = !matches!(s.style.fill, Fill::None) && !matches!(kind, SymbolKind::Line { .. });
            filled && contains(&path, p, s.style.fill_rule)
        }
    }
}

/// Point-in-shape test with every subpath treated as closed, as SVG fills do.
fn contains(path: &BezPath, p: Point, rule: FillRule) -> bool {
    let mut closed = BezPath::new();
    let mut open = false;
    for el in path.elements() {
        match el {
            PathEl::MoveTo(_) => {
                if open {
                    closed.close_path();
                }
                open = true;
            }
            PathEl::ClosePath => open = false,
            _ => {}
        }
        closed.push(*el);
    }
    if open {
        closed.close_path();
    }
    let w = closed.winding(p);
    match rule {
        FillRule::NonZero => w != 0,
        FillRule::EvenOdd => w % 2 != 0,
    }
}

/// Symbols lying entirely inside `r` (rubber-band selection).
pub fn select_in_rect(doc: &Document, r: Rect) -> Selection {
    let r = r.abs();
    (0..doc.symbols.len())
        .filter(|&i| doc.symbols[i].bounds(Affine::IDENTITY).is_some_and(|b| r.contains_rect(b)))
        .collect()
}

pub fn selection_bounds(doc: &Document, sel: &[usize]) -> Option<Rect> {
    sel.iter().filter_map(|&i| doc.symbols.get(i)?.bounds(Affine::IDENTITY)).reduce(|a, b| a.union(b))
}

// ---- Edit menu ---------------------------------------------------------------------

/// Remove the selected symbols, returning them in drawing order.
pub fn delete(doc: &mut Document, sel: &[usize]) -> Vec<Symbol> {
    let mut removed = Vec::new();
    for &i in sel.iter().rev() {
        if i < doc.symbols.len() {
            removed.push(doc.symbols.remove(i));
        }
    }
    removed.reverse();
    removed
}

pub fn copy(doc: &Document, sel: &[usize]) -> Vec<Symbol> {
    sel.iter().filter_map(|&i| doc.symbols.get(i).cloned()).collect()
}

/// Add symbols on top of the drawing, offset by `offset`; returns their selection.
pub fn paste(doc: &mut Document, symbols: &[Symbol], offset: Vec2) -> Selection {
    let start = doc.symbols.len();
    for s in symbols {
        let mut s = s.clone();
        s.id = None; // ids must stay unique
        s.transform = Affine::translate(offset) * s.transform;
        doc.symbols.push(s);
    }
    (start..doc.symbols.len()).collect()
}

/// Edit > Duplicate: copies placed slightly down and to the right.
pub const DUPLICATE_OFFSET: Vec2 = Vec2::new(PX_PER_INCH / 8.0, PX_PER_INCH / 8.0);

pub fn duplicate(doc: &mut Document, sel: &[usize]) -> Selection {
    let copies = copy(doc, sel);
    paste(doc, &copies, DUPLICATE_OFFSET)
}

// ---- transforms ------------------------------------------------------------------

/// Apply `a` (in page coordinates) to every selected symbol.
pub fn transform(doc: &mut Document, sel: &[usize], a: Affine) {
    for &i in sel {
        if let Some(s) = doc.symbols.get_mut(i) {
            s.transform = a * s.transform;
        }
    }
}

pub fn move_by(doc: &mut Document, sel: &[usize], d: Vec2) {
    transform(doc, sel, Affine::translate(d));
}

/// The affine that maps rectangle `from` onto rectangle `to`.
pub fn rect_to_rect(from: Rect, to: Rect) -> Affine {
    let sx = if from.width().abs() < 1e-9 { 1.0 } else { to.width() / from.width() };
    let sy = if from.height().abs() < 1e-9 { 1.0 } else { to.height() / from.height() };
    Affine::translate((to.x0, to.y0)) * Affine::scale_non_uniform(sx, sy) * Affine::translate((-from.x0, -from.y0))
}

/// Change > Flip, about the centre of the selection.
pub fn flip(doc: &mut Document, sel: &[usize], horizontal: bool) {
    let Some(b) = selection_bounds(doc, sel) else { return };
    let c = b.center().to_vec2();
    let m = if horizontal { Affine::scale_non_uniform(-1.0, 1.0) } else { Affine::scale_non_uniform(1.0, -1.0) };
    transform(doc, sel, Affine::translate(c) * m * Affine::translate(-c));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
    Top,
    Middle,
    Bottom,
    /// Centre horizontally on the page.
    PageCenter,
    /// Centre vertically on the page.
    PageMiddle,
}

/// Change > Align. Edges align with the selection's overall bounds; with a single
/// symbol only the page alignments do anything.
pub fn align(doc: &mut Document, sel: &[usize], how: Align) {
    let Some(all) = selection_bounds(doc, sel) else { return };
    let page = doc.page.rect();
    for &i in sel {
        let Some(b) = doc.symbols.get(i).and_then(|s| s.bounds(Affine::IDENTITY)) else { continue };
        let d = match how {
            Align::Left => Vec2::new(all.x0 - b.x0, 0.0),
            Align::Right => Vec2::new(all.x1 - b.x1, 0.0),
            Align::Center => Vec2::new(all.center().x - b.center().x, 0.0),
            Align::Top => Vec2::new(0.0, all.y0 - b.y0),
            Align::Bottom => Vec2::new(0.0, all.y1 - b.y1),
            Align::Middle => Vec2::new(0.0, all.center().y - b.center().y),
            Align::PageCenter => Vec2::new(page.center().x - b.center().x, 0.0),
            Align::PageMiddle => Vec2::new(0.0, page.center().y - b.center().y),
        };
        move_by(doc, &[i], d);
    }
}

/// Size of one ruler division in px.
pub fn ruler_step(r: &Rulers) -> f64 {
    r.units.px_per_unit() / r.divisions.max(1) as f64
}

pub fn snap_point(p: Point, r: &Rulers) -> Point {
    let s = ruler_step(r);
    Point::new((p.x / s).round() * s, (p.y / s).round() * s)
}

/// Change > Align > To Ruler: move each symbol so its top-left corner sits on the
/// nearest ruler division.
pub fn align_to_ruler(doc: &mut Document, sel: &[usize]) {
    let rulers = doc.rulers;
    for &i in sel {
        let Some(b) = doc.symbols.get(i).and_then(|s| s.bounds(Affine::IDENTITY)) else { continue };
        let p = snap_point(b.origin(), &rulers);
        move_by(doc, &[i], p - b.origin());
    }
}

// ---- Change > Order / Arrange ---------------------------------------------------------

pub fn to_front(doc: &mut Document, sel: &[usize]) -> Selection {
    let moved = delete(doc, sel);
    let start = doc.symbols.len();
    doc.symbols.extend(moved);
    (start..doc.symbols.len()).collect()
}

pub fn to_back(doc: &mut Document, sel: &[usize]) -> Selection {
    let moved = delete(doc, sel);
    let n = moved.len();
    doc.symbols.splice(0..0, moved);
    (0..n).collect()
}

/// Group the selection (at least two symbols). The group takes the place of the
/// topmost member.
pub fn group(doc: &mut Document, sel: &[usize]) -> Selection {
    if sel.len() < 2 {
        return sel.to_vec();
    }
    let top = *sel.last().unwrap();
    let pos = top + 1 - sel.len();
    let children = delete(doc, sel);
    doc.symbols.insert(pos, Symbol::new(SymbolKind::Group(Group { children, blend: None })));
    vec![pos]
}

/// Ungroup every selected group, pushing the group's transform into its members.
pub fn ungroup(doc: &mut Document, sel: &[usize]) -> Selection {
    let mut new_sel = Vec::new();
    let mut shift = 0;
    for &i in sel {
        let i = i + shift;
        let is_group = matches!(doc.symbols.get(i).map(|s| &s.kind), Some(SymbolKind::Group(_)));
        if !is_group {
            new_sel.push(i);
            continue;
        }
        let g = doc.symbols.remove(i);
        let SymbolKind::Group(grp) = g.kind else { unreachable!() };
        let n = grp.children.len();
        for (k, mut c) in grp.children.into_iter().enumerate() {
            c.transform = g.transform * c.transform;
            doc.symbols.insert(i + k, c);
            new_sel.push(i + k);
        }
        shift += n.saturating_sub(1);
        if n == 0 {
            shift = shift.saturating_sub(1);
        }
    }
    new_sel
}

// ---- Change > Fit Text to Curve ----------------------------------------------------

/// The two symbols Fit Text to Curve works on: (text, curve), if the selection is
/// exactly one straight text and one shape with an outline.
pub fn fit_pair(doc: &Document, sel: &[usize]) -> Option<(usize, usize)> {
    let [a, b] = sel else { return None };
    let is_text = |i: usize| matches!(&doc.symbols[i].kind, SymbolKind::Text(t) if t.path.is_none());
    let is_path =
        |i: usize| !matches!(doc.symbols[i].kind, SymbolKind::Text(_) | SymbolKind::Group(_) | SymbolKind::Bitmap(_));
    if is_text(*a) && is_path(*b) {
        Some((*a, *b))
    } else if is_text(*b) && is_path(*a) {
        Some((*b, *a))
    } else {
        None
    }
}

/// Change > Fit Text to Curve: the text takes the shape's outline as its path and
/// the shape is removed (Unfit puts it back).
pub fn fit_text_to_curve(doc: &mut Document, sel: &[usize]) -> Selection {
    let Some((ti, ci)) = fit_pair(doc, sel) else { return sel.to_vec() };
    let curve = &doc.symbols[ci];
    let outline = match curve.kind {
        // Ellipses start at 6 o'clock and run clockwise (up the left, over the top),
        // so centred text sits upright across the top: the usual "text round a circle".
        SymbolKind::Ellipse { center, rx, ry } => {
            let a = EllipticArc { center, rx, ry, start_angle: 90.0, sweep_angle: 360.0 };
            let mut p = BezPath::new();
            p.move_to(a.start_point());
            p.extend(a.kurbo_arc().append_iter(0.05));
            p
        }
        ref k => match k.outline() {
            Some(o) => o,
            None => return sel.to_vec(),
        },
    };
    let page = curve.transform * outline;
    let text_t = doc.symbols[ti].transform;
    if let SymbolKind::Text(t) = &mut doc.symbols[ti].kind {
        let local = text_t.inverse() * page;
        if let Some(start) = local.elements().first().and_then(|e| e.end_point()) {
            t.origin = start;
        }
        t.path = Some(local);
    }
    doc.symbols.remove(ci);
    vec![if ci < ti { ti - 1 } else { ti }]
}

/// Undo a fit: the path becomes an ordinary hairline curve again, just below the
/// text, and the text goes back to straight lines starting where the path did.
pub fn unfit_text(doc: &mut Document, sel: &[usize]) -> Selection {
    let mut out = Vec::new();
    let mut shift = 0;
    for &i in sel {
        let i = i + shift;
        let Some(s) = doc.symbols.get_mut(i) else { continue };
        let t_aff = s.transform;
        let SymbolKind::Text(t) = &mut s.kind else {
            out.push(i);
            continue;
        };
        let Some(path) = t.path.take() else {
            out.push(i);
            continue;
        };
        if let Some(start) = path.elements().first().and_then(|e| e.end_point()) {
            t.origin = start;
        }
        let curve =
            Symbol::new(SymbolKind::Curve(Curve { path: t_aff * path, nodes: vec![], connected: false, chain: false }));
        doc.symbols.insert(i, curve);
        out.push(i);
        out.push(i + 1);
        shift += 1;
    }
    out
}

// ---- styles -------------------------------------------------------------------------

/// Apply `f` to the style of every selected symbol, including group members.
pub fn restyle(doc: &mut Document, sel: &[usize], f: &dyn Fn(&mut Style)) {
    fn go(s: &mut Symbol, f: &dyn Fn(&mut Style)) {
        match &mut s.kind {
            SymbolKind::Group(g) => g.children.iter_mut().for_each(|c| go(c, f)),
            SymbolKind::Bitmap(_) => {}
            _ => f(&mut s.style),
        }
    }
    for &i in sel {
        if let Some(s) = doc.symbols.get_mut(i) {
            go(s, f);
        }
    }
}

// ---- creating symbols ---------------------------------------------------------------

/// Shapes drawn with a single drag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragShape {
    Line,
    Rect,
    RoundRect,
    /// The ellipse of a pie or arc; the angles are set afterwards.
    Ellipse,
}

/// Default rounded-rectangle corner radius: 1/8 inch, limited by the size.
pub const ROUND_RADIUS: f64 = PX_PER_INCH / 8.0;

/// `p1` moved onto the nearest 45° direction from `p0`, keeping its distance
/// (Ctrl with the Line and Polyline tools).
pub fn constrain_45(p0: Point, p1: Point) -> Point {
    let d = p1 - p0;
    let a = (d.atan2() / std::f64::consts::FRAC_PI_4).round() * std::f64::consts::FRAC_PI_4;
    p0 + Vec2::from_angle(a) * d.hypot()
}

/// Geometry for a drag from `p0` to `p1`. `constrain` (Ctrl in Draw) gives
/// squares and circles, and 45° steps for lines. Returns `None` for a drag too small
/// to make a symbol.
pub fn shape_from_drag(shape: DragShape, p0: Point, mut p1: Point, constrain: bool) -> Option<SymbolKind> {
    let d = p1 - p0;
    if constrain {
        p1 = match shape {
            DragShape::Line => constrain_45(p0, p1),
            _ => {
                let m = d.x.abs().max(d.y.abs());
                p0 + Vec2::new(m.copysign(d.x), m.copysign(d.y))
            }
        };
    }
    let d = p1 - p0;
    if d.hypot() < 0.5 {
        return None;
    }
    let r = Rect::from_points(p0, p1);
    let flat = r.width() < 0.5 || r.height() < 0.5;
    Some(match shape {
        DragShape::Line => SymbolKind::Line { p0, p1 },
        _ if flat => return None,
        DragShape::Rect => SymbolKind::Rect { rect: r, rx: 0.0, ry: 0.0 },
        DragShape::RoundRect => {
            let rad = ROUND_RADIUS.min(r.width() / 4.0).min(r.height() / 4.0);
            SymbolKind::Rect { rect: r, rx: rad, ry: rad }
        }
        DragShape::Ellipse => SymbolKind::Ellipse { center: r.center(), rx: r.width() / 2.0, ry: r.height() / 2.0 },
    })
}

/// Angle in degrees (our convention: clockwise on screen from 3 o'clock) of `p`
/// as seen on an ellipse, compensating for unequal radii.
pub fn ellipse_angle(center: Point, rx: f64, ry: f64, p: Point) -> f64 {
    let v = p - center;
    (v.y / ry.max(1e-9)).atan2(v.x / rx.max(1e-9)).to_degrees()
}

/// Sweep from `start` to `end` going clockwise, in (0, 360].
pub fn clockwise_sweep(start: f64, end: f64) -> f64 {
    let s = (end - start).rem_euclid(360.0);
    if s < 1e-6 {
        360.0
    } else {
        s
    }
}

/// A smooth curve through `points` (Catmull-Rom, converted to cubic Beziers).
/// All nodes are smooth except the ends of an open curve.
pub fn smooth_curve(points: &[Point], closed: bool) -> Curve {
    let n = points.len();
    let mut path = BezPath::new();
    if n == 0 {
        return Curve::default();
    }
    path.move_to(points[0]);
    if n == 1 {
        return Curve { path, nodes: vec![NodeKind::Cusp], connected: false, chain: false };
    }
    let get = |i: isize| -> Point {
        if closed {
            points[i.rem_euclid(n as isize) as usize]
        } else {
            points[i.clamp(0, n as isize - 1) as usize]
        }
    };
    let segs = if closed { n } else { n - 1 };
    for i in 0..segs as isize {
        let (p0, p1, p2, p3) = (get(i - 1), get(i), get(i + 1), get(i + 2));
        let c1 = p1 + (p2 - p0) / 6.0;
        let c2 = p2 - (p3 - p1) / 6.0;
        path.curve_to(c1, c2, p2);
    }
    let mut nodes = vec![NodeKind::Smooth; n];
    if closed {
        path.close_path();
    } else {
        nodes[0] = NodeKind::Cusp;
        nodes[n - 1] = NodeKind::Cusp;
    }
    Curve { path, nodes, connected: false, chain: false }
}

/// Simplify a sampled freehand stroke (Ramer-Douglas-Peucker, tolerance `tol` px)
/// and smooth it into a Bezier path.
pub fn freehand_path(samples: &[Point], tol: f64) -> Option<BezPath> {
    if samples.len() < 2 {
        return None;
    }
    let pts = simplify(samples, tol);
    if pts.len() < 2 || (pts[0] - pts[pts.len() - 1]).hypot() < 0.5 && pts.len() < 3 {
        return None;
    }
    Some(smooth_curve(&pts, false).path)
}

/// Ramer-Douglas-Peucker polyline simplification.
pub fn simplify(pts: &[Point], tol: f64) -> Vec<Point> {
    fn rdp(pts: &[Point], tol: f64, out: &mut Vec<Point>) {
        let (a, b) = (pts[0], pts[pts.len() - 1]);
        let ab = b - a;
        let len = ab.hypot();
        let (mut worst, mut idx) = (0.0, 0);
        for (i, p) in pts.iter().enumerate().take(pts.len() - 1).skip(1) {
            let d = if len < 1e-12 { (*p - a).hypot() } else { ab.cross(*p - a).abs() / len };
            if d > worst {
                worst = d;
                idx = i;
            }
        }
        if worst > tol {
            rdp(&pts[..=idx], tol, out);
            out.pop();
            rdp(&pts[idx..], tol, out);
        } else {
            out.push(a);
            out.push(b);
        }
    }
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut out = Vec::new();
    rdp(pts, tol, &mut out);
    out
}

// ---- undo ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UndoMode {
    /// Draw 3: one level; Undo again undoes the undo.
    Classic,
    /// Many levels, with a separate Redo.
    MultiLevel,
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub document: Document,
    pub selection: Selection,
}

/// Undo history of whole-document snapshots (drawings are small; this keeps every
/// command trivially undoable).
#[derive(Clone, Debug)]
pub struct History {
    pub mode: UndoMode,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    limit: usize,
}

impl History {
    pub fn new(mode: UndoMode) -> Self {
        History { mode, undo: Vec::new(), redo: Vec::new(), limit: 200 }
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    /// Record the state *before* a change.
    pub fn record(&mut self, doc: &Document, sel: &[usize]) {
        self.redo.clear();
        self.undo.push(Snapshot { document: doc.clone(), selection: sel.to_vec() });
        let keep = if self.mode == UndoMode::Classic { 1 } else { self.limit };
        if self.undo.len() > keep {
            let extra = self.undo.len() - keep;
            self.undo.drain(..extra);
        }
    }

    /// Drop the last record (a drag that ended without changing anything).
    pub fn discard_last(&mut self) {
        self.undo.pop();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty() || (self.mode == UndoMode::Classic && !self.redo.is_empty())
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Undo. In classic mode, undoing right after an undo restores the change.
    pub fn undo(&mut self, doc: &mut Document, sel: &mut Selection) -> bool {
        if let Some(s) = self.undo.pop() {
            self.redo.push(Snapshot {
                document: std::mem::replace(doc, s.document),
                selection: std::mem::replace(sel, s.selection),
            });
            true
        } else if self.mode == UndoMode::Classic {
            self.redo(doc, sel)
        } else {
            false
        }
    }

    pub fn redo(&mut self, doc: &mut Document, sel: &mut Selection) -> bool {
        match self.redo.pop() {
            Some(s) => {
                self.undo.push(Snapshot {
                    document: std::mem::replace(doc, s.document),
                    selection: std::mem::replace(sel, s.selection),
                });
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Color;

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64, filled: bool) -> Symbol {
        let mut s = Symbol::new(SymbolKind::Rect { rect: Rect::new(x0, y0, x1, y1), rx: 0.0, ry: 0.0 });
        if filled {
            s.style.fill = Fill::Solid(Color::BLACK);
        }
        s
    }

    fn doc_with(symbols: Vec<Symbol>) -> Document {
        Document { symbols, ..Document::default() }
    }

    #[test]
    fn hit_outline_vs_fill() {
        let doc = doc_with(vec![rect(0.0, 0.0, 100.0, 100.0, true), rect(50.0, 50.0, 150.0, 150.0, false)]);
        // Inside the unfilled top rect but not near its edge: falls through to the filled one.
        assert_eq!(hit_test(&doc, Point::new(75.0, 75.0), 2.0), Some(0));
        // On the unfilled rect's edge.
        assert_eq!(hit_test(&doc, Point::new(50.0, 120.0), 2.0), Some(1));
        assert_eq!(hit_test(&doc, Point::new(51.5, 120.0), 2.0), Some(1));
        assert_eq!(hit_test(&doc, Point::new(120.0, 120.0), 2.0), None);
        assert_eq!(hit_test(&doc, Point::new(200.0, 200.0), 2.0), None);
    }

    #[test]
    fn hit_respects_transform_width_and_groups() {
        let mut thick = Symbol::new(SymbolKind::Line { p0: Point::new(0.0, 0.0), p1: Point::new(100.0, 0.0) });
        thick.style.line.width = LineWidth::Width(10.0);
        let thick = thick.with_transform(Affine::translate((0.0, 50.0)));
        let g = Symbol::new(SymbolKind::Group(Group { children: vec![thick], blend: None }))
            .with_transform(Affine::translate((10.0, 0.0)));
        let doc = doc_with(vec![g]);
        assert_eq!(hit_test(&doc, Point::new(60.0, 54.0), 1.0), Some(0));
        assert_eq!(hit_test(&doc, Point::new(60.0, 57.0), 1.0), None);
        assert_eq!(hit_test(&doc, Point::new(3.0, 50.0), 1.0), None);
    }

    #[test]
    fn open_filled_path_is_hit_inside() {
        let mut p = BezPath::new();
        p.move_to((0.0, 0.0));
        p.line_to((100.0, 0.0));
        p.line_to((50.0, 100.0));
        let mut s = Symbol::new(SymbolKind::Curve(Curve { path: p, nodes: vec![], connected: false, chain: false }));
        s.style.fill = Fill::Solid(Color::BLACK);
        assert!(symbol_hit(&s, Affine::IDENTITY, Point::new(50.0, 40.0), 1.0));
    }

    #[test]
    fn rubber_band_needs_whole_symbol() {
        let doc = doc_with(vec![rect(10.0, 10.0, 20.0, 20.0, false), rect(15.0, 15.0, 40.0, 40.0, false)]);
        assert_eq!(select_in_rect(&doc, Rect::new(0.0, 0.0, 30.0, 30.0)), vec![0]);
        assert_eq!(select_in_rect(&doc, Rect::new(50.0, 50.0, 0.0, 0.0)), vec![0, 1]);
    }

    #[test]
    fn order_group_ungroup() {
        let mut doc = doc_with((0..4).map(|i| rect(i as f64, 0.0, i as f64 + 1.0, 1.0, false)).collect());
        let tag =
            |d: &Document| -> Vec<f64> { d.symbols.iter().map(|s| s.bounds(Affine::IDENTITY).unwrap().x0).collect() };
        assert_eq!(to_front(&mut doc, &[0, 2]), vec![2, 3]);
        assert_eq!(tag(&doc), vec![1.0, 3.0, 0.0, 2.0]);
        assert_eq!(to_back(&mut doc, &[3]), vec![0]);
        assert_eq!(tag(&doc), vec![2.0, 1.0, 3.0, 0.0]);
        let g = group(&mut doc, &[1, 3]);
        assert_eq!(g, vec![2]);
        assert_eq!(doc.symbols.len(), 3);
        // Moving the group moves its members; ungrouping keeps them in place.
        move_by(&mut doc, &g, Vec2::new(10.0, 0.0));
        let u = ungroup(&mut doc, &g);
        assert_eq!(u, vec![2, 3]);
        assert_eq!(tag(&doc), vec![2.0, 3.0, 11.0, 10.0]);
        assert!(doc.symbols.iter().all(|s| !matches!(s.kind, SymbolKind::Group(_))));
    }

    #[test]
    fn ungroup_several_keeps_indices_right() {
        let mut doc = doc_with((0..4).map(|i| rect(i as f64, 0.0, i as f64 + 1.0, 1.0, false)).collect());
        let g1 = group(&mut doc, &[0, 1]); // [G(0,1), 2, 3]
        assert_eq!(g1, vec![0]);
        let g2 = group(&mut doc, &[1, 2]); // [G(0,1), G(2,3)]
        assert_eq!(g2, vec![1]);
        let sel = ungroup(&mut doc, &[0, 1]);
        assert_eq!(sel, vec![0, 1, 2, 3]);
        assert_eq!(doc.symbols.len(), 4);
    }

    #[test]
    fn flip_align_duplicate() {
        let mut doc = doc_with(vec![rect(0.0, 0.0, 10.0, 10.0, false), rect(30.0, 5.0, 50.0, 25.0, false)]);
        flip(&mut doc, &[0, 1], true);
        let b: Vec<Rect> = doc.symbols.iter().map(|s| s.bounds(Affine::IDENTITY).unwrap()).collect();
        assert_eq!(b[0], Rect::new(40.0, 0.0, 50.0, 10.0));
        assert_eq!(b[1], Rect::new(0.0, 5.0, 20.0, 25.0));
        align(&mut doc, &[0, 1], Align::Top);
        assert_eq!(doc.symbols[1].bounds(Affine::IDENTITY).unwrap().y0, 0.0);
        align(&mut doc, &[0], Align::PageCenter);
        assert!((doc.symbols[0].bounds(Affine::IDENTITY).unwrap().center().x - doc.page.width / 2.0).abs() < 1e-9);
        let d = duplicate(&mut doc, &[1]);
        assert_eq!(d, vec![2]);
        let b2 = doc.symbols[2].bounds(Affine::IDENTITY).unwrap();
        assert_eq!(b2.origin(), Point::new(12.0, 12.0));
    }

    #[test]
    fn align_to_ruler_snaps_corner() {
        let mut doc = doc_with(vec![rect(13.0, 37.0, 20.0, 40.0, false)]);
        doc.rulers.units = Units::Inches;
        doc.rulers.divisions = 8;
        align_to_ruler(&mut doc, &[0]); // 1/8 inch = 12 px divisions
        assert_eq!(doc.symbols[0].bounds(Affine::IDENTITY).unwrap().origin(), Point::new(12.0, 36.0));
    }

    #[test]
    fn drag_shapes() {
        let p0 = Point::new(10.0, 10.0);
        assert_eq!(
            shape_from_drag(DragShape::Rect, p0, Point::new(0.0, 30.0), false),
            Some(SymbolKind::Rect { rect: Rect::new(0.0, 10.0, 10.0, 30.0), rx: 0.0, ry: 0.0 })
        );
        // constrain_45 keeps the length and picks the nearest 45° step.
        let c = constrain_45(Point::new(10.0, 10.0), Point::new(110.0, 30.0));
        assert!((c - Point::new(10.0 + 20.0f64.hypot(100.0), 10.0)).hypot() < 1e-9);
        let c = constrain_45(Point::ZERO, Point::new(-40.0, 37.0));
        assert!((c.x + c.y).abs() < 1e-9 && c.x < 0.0);
        // Ctrl: circle and 45 degree line.
        assert_eq!(
            shape_from_drag(DragShape::Ellipse, p0, Point::new(30.0, 15.0), true),
            Some(SymbolKind::Ellipse { center: Point::new(20.0, 20.0), rx: 10.0, ry: 10.0 })
        );
        match shape_from_drag(DragShape::Line, p0, Point::new(30.0, 28.0), true) {
            Some(SymbolKind::Line { p1, .. }) => assert!((p1.x - p1.y).abs() < 1e-9),
            k => panic!("{k:?}"),
        }
        assert_eq!(shape_from_drag(DragShape::Rect, p0, Point::new(10.2, 40.0), false), None);
        assert!(shape_from_drag(DragShape::Line, p0, Point::new(10.0, 40.0), false).is_some());
    }

    #[test]
    fn angles() {
        let c = Point::new(0.0, 0.0);
        assert!((ellipse_angle(c, 20.0, 10.0, Point::new(0.0, 10.0)) - 90.0).abs() < 1e-9);
        assert!((ellipse_angle(c, 20.0, 10.0, Point::new(20.0, 10.0)) - 45.0).abs() < 1e-9);
        assert_eq!(clockwise_sweep(350.0, 10.0), 20.0);
        assert_eq!(clockwise_sweep(90.0, 0.0), 270.0);
        assert_eq!(clockwise_sweep(30.0, 30.0), 360.0);
    }

    #[test]
    fn curves_pass_through_points() {
        let pts = [Point::new(0.0, 0.0), Point::new(10.0, 10.0), Point::new(20.0, 0.0), Point::new(30.0, 10.0)];
        let c = smooth_curve(&pts, false);
        let ends: Vec<Point> = c.path.elements().iter().filter_map(|e| e.end_point()).collect();
        assert_eq!(ends, pts.to_vec());
        assert_eq!(c.nodes, vec![NodeKind::Cusp, NodeKind::Smooth, NodeKind::Smooth, NodeKind::Cusp]);
        let closed = smooth_curve(&pts, true);
        assert_eq!(closed.path.elements().len(), 1 + 4 + 1);
        // Freehand: a noisy straight line collapses to a single segment.
        let noisy: Vec<Point> = (0..50).map(|i| Point::new(i as f64, if i % 2 == 0 { 0.2 } else { -0.2 })).collect();
        let f = freehand_path(&noisy, 1.0).unwrap();
        assert_eq!(f.elements().len(), 2);
    }

    #[test]
    fn fit_and_unfit_text() {
        let text = Symbol::new(SymbolKind::Text(Text::new(Point::new(0.0, 0.0), "Hi")))
            .with_transform(Affine::translate((100.0, 0.0)));
        let arc = Symbol::new(SymbolKind::Line { p0: Point::new(10.0, 50.0), p1: Point::new(200.0, 50.0) });
        let mut doc = doc_with(vec![arc, text]);
        assert_eq!(fit_pair(&doc, &[0, 1]), Some((1, 0)));
        assert_eq!(fit_pair(&doc, &[0]), None);
        let sel = fit_text_to_curve(&mut doc, &[0, 1]);
        assert_eq!(sel, vec![0]);
        assert_eq!(doc.symbols.len(), 1);
        let SymbolKind::Text(t) = &doc.symbols[0].kind else { panic!() };
        // The path is in the text's own coordinates (its transform moves it back).
        let p = t.path.as_ref().unwrap();
        assert_eq!(p.elements()[0].end_point(), Some(Point::new(-90.0, 50.0)));
        // Text on a path can't be fitted again.
        assert_eq!(fit_pair(&doc, &[0]), None);
        let sel = unfit_text(&mut doc, &[0]);
        assert_eq!(sel, vec![0, 1]);
        assert!(
            matches!(&doc.symbols[1].kind, SymbolKind::Text(t) if t.path.is_none() && t.origin == Point::new(-90.0, 50.0))
        );
        let b = doc.symbols[0].bounds(Affine::IDENTITY).unwrap();
        assert_eq!((b.x0, b.y0, b.x1), (10.0, 50.0, 200.0));
    }

    #[test]
    fn classic_undo_toggles() {
        let mut doc = doc_with(vec![rect(0.0, 0.0, 1.0, 1.0, false)]);
        let mut sel = vec![0];
        let mut h = History::new(UndoMode::Classic);
        h.record(&doc, &sel);
        delete(&mut doc, &sel);
        sel.clear();
        h.record(&doc, &sel);
        doc.symbols.push(rect(5.0, 5.0, 6.0, 6.0, false));
        // Only the last change can be undone...
        assert!(h.undo(&mut doc, &mut sel));
        assert_eq!(doc.symbols.len(), 0);
        // ...and undoing again undoes the undo.
        assert!(h.can_undo());
        assert!(h.undo(&mut doc, &mut sel));
        assert_eq!(doc.symbols.len(), 1);
        assert!(h.undo(&mut doc, &mut sel));
        assert_eq!(doc.symbols.len(), 0);
    }

    #[test]
    fn multi_level_undo_redo() {
        let mut doc = Document::default();
        let mut sel = vec![];
        let mut h = History::new(UndoMode::MultiLevel);
        for i in 0..3 {
            h.record(&doc, &sel);
            doc.symbols.push(rect(i as f64, 0.0, i as f64 + 1.0, 1.0, false));
        }
        assert!(h.undo(&mut doc, &mut sel));
        assert!(h.undo(&mut doc, &mut sel));
        assert_eq!(doc.symbols.len(), 1);
        assert!(h.redo(&mut doc, &mut sel));
        assert_eq!(doc.symbols.len(), 2);
        h.record(&doc, &sel); // a new change clears redo
        assert!(!h.can_redo());
        assert!(h.undo(&mut doc, &mut sel) && h.undo(&mut doc, &mut sel) && h.undo(&mut doc, &mut sel));
        assert_eq!(doc.symbols.len(), 0);
        assert!(!h.undo(&mut doc, &mut sel));
    }
}
