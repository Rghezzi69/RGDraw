//! Point editing (Reshape Points, Reshape Bezier, Smooth, Unsmooth) and
//! Change > Arrange > Connect / Disconnect.
//!
//! Paths are edited as a [`NodePath`]: per subpath, a list of points (nodes), each
//! with optional incoming and outgoing Bezier control points. A segment between two
//! nodes is a straight line when neither side has a control point, otherwise a cubic
//! Bezier (a missing control sits on its node). A closed subpath's closing segment
//! runs from the last node back to the first; the start point is never repeated.
//!
//! All coordinates here are the symbol's local coordinates; callers map pointer
//! positions through the inverse of `Symbol::transform`.

use crate::edit::Selection;
use crate::model::*;
use kurbo::{Affine, BezPath, CubicBez, Line, ParamCurve, ParamCurveNearest, PathEl, PathSeg, Point};

const EPS: f64 = 1e-6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Node {
    pub p: Point,
    pub c_in: Option<Point>,
    pub c_out: Option<Point>,
    pub kind: NodeKind,
}

impl Node {
    pub fn corner(p: Point) -> Self {
        Node { p, c_in: None, c_out: None, kind: NodeKind::Cusp }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct SubPath {
    pub nodes: Vec<Node>,
    pub closed: bool,
}

impl SubPath {
    /// Number of segments: n-1 open, n closed.
    pub fn segment_count(&self) -> usize {
        match (self.nodes.len(), self.closed) {
            (0, _) => 0,
            (n, true) => n,
            (n, false) => n - 1,
        }
    }

    fn seg_ends(&self, j: usize) -> (usize, usize) {
        (j, (j + 1) % self.nodes.len())
    }

    pub fn segment(&self, j: usize) -> PathSeg {
        let (a, b) = self.seg_ends(j);
        let (na, nb) = (&self.nodes[a], &self.nodes[b]);
        if na.c_out.is_none() && nb.c_in.is_none() {
            PathSeg::Line(Line::new(na.p, nb.p))
        } else {
            PathSeg::Cubic(CubicBez::new(na.p, na.c_out.unwrap_or(na.p), nb.c_in.unwrap_or(nb.p), nb.p))
        }
    }

    pub fn reversed(&self) -> SubPath {
        let nodes = self.nodes.iter().rev().map(|n| Node { c_in: n.c_out, c_out: n.c_in, ..*n }).collect();
        SubPath { nodes, closed: self.closed }
    }
}

/// Identifies a node: (subpath, index).
pub type NodeId = (usize, usize);

#[derive(Clone, Debug, PartialEq, Default)]
pub struct NodePath {
    pub subpaths: Vec<SubPath>,
}

impl NodePath {
    /// Build from a Bezier path. `kinds` gives smooth/cusp per node if known.
    pub fn from_bez(path: &BezPath, kinds: &[NodeKind]) -> NodePath {
        let mut subs: Vec<SubPath> = Vec::new();
        let mut cur: Option<SubPath> = None;
        // Where drawing continues after a ClosePath without a MoveTo (SVG rule).
        let mut restart = Point::ORIGIN;
        fn finish(cur: &mut Option<SubPath>, subs: &mut Vec<SubPath>) {
            if let Some(mut s) = cur.take() {
                if s.closed && s.nodes.len() > 1 {
                    let (first, last) = (s.nodes[0].p, s.nodes[s.nodes.len() - 1].p);
                    if (first - last).hypot() < EPS {
                        let last = s.nodes.pop().unwrap();
                        s.nodes[0].c_in = last.c_in;
                    }
                }
                if !s.nodes.is_empty() {
                    subs.push(s);
                }
            }
        }
        for el in path.elements() {
            if !matches!(el, PathEl::MoveTo(_) | PathEl::ClosePath) && cur.is_none() {
                cur = Some(SubPath { nodes: vec![Node::corner(restart)], closed: false });
            }
            match *el {
                PathEl::MoveTo(p) => {
                    finish(&mut cur, &mut subs);
                    cur = Some(SubPath { nodes: vec![Node::corner(p)], closed: false });
                    restart = p;
                }
                PathEl::LineTo(p) => cur.as_mut().unwrap().nodes.push(Node::corner(p)),
                PathEl::QuadTo(q, p) => {
                    let s = cur.as_mut().unwrap();
                    let l = s.nodes.last_mut().unwrap();
                    l.c_out = Some(l.p + (q - l.p) * (2.0 / 3.0));
                    s.nodes.push(Node { p, c_in: Some(p + (q - p) * (2.0 / 3.0)), c_out: None, kind: NodeKind::Cusp });
                }
                PathEl::CurveTo(c1, c2, p) => {
                    let s = cur.as_mut().unwrap();
                    s.nodes.last_mut().unwrap().c_out = Some(c1);
                    s.nodes.push(Node { p, c_in: Some(c2), c_out: None, kind: NodeKind::Cusp });
                }
                PathEl::ClosePath => {
                    if let Some(s) = &mut cur {
                        s.closed = true;
                    }
                    finish(&mut cur, &mut subs);
                }
            }
        }
        finish(&mut cur, &mut subs);
        let mut np = NodePath { subpaths: subs };
        let count: usize = np.subpaths.iter().map(|s| s.nodes.len()).sum();
        if kinds.len() == count {
            let mut k = kinds.iter();
            for s in &mut np.subpaths {
                for n in &mut s.nodes {
                    n.kind = *k.next().unwrap();
                }
            }
        } else {
            np.infer_kinds();
        }
        np
    }

    /// Mark nodes smooth where both controls exist and are in line.
    pub fn infer_kinds(&mut self) {
        for s in &mut self.subpaths {
            for n in &mut s.nodes {
                n.kind = match (n.c_in, n.c_out) {
                    (Some(a), Some(b)) => {
                        let (u, v) = (n.p - a, b - n.p);
                        let smooth = u.hypot() > EPS
                            && v.hypot() > EPS
                            && (u.cross(v) / (u.hypot() * v.hypot())).abs() < 1e-3
                            && u.dot(v) > 0.0;
                        if smooth {
                            NodeKind::Smooth
                        } else {
                            NodeKind::Cusp
                        }
                    }
                    _ => NodeKind::Cusp,
                };
            }
        }
    }

    pub fn from_points(points: &[Point], closed: bool) -> NodePath {
        NodePath { subpaths: vec![SubPath { nodes: points.iter().map(|p| Node::corner(*p)).collect(), closed }] }
    }

    pub fn to_bez(&self) -> BezPath {
        let mut b = BezPath::new();
        for s in &self.subpaths {
            let Some(first) = s.nodes.first() else { continue };
            b.move_to(first.p);
            for j in 0..s.segment_count() {
                let last_closing = s.closed && j == s.nodes.len() - 1;
                match s.segment(j) {
                    PathSeg::Line(l) => {
                        if !last_closing {
                            b.line_to(l.p1);
                        }
                    }
                    PathSeg::Cubic(c) => b.curve_to(c.p1, c.p2, c.p3),
                    PathSeg::Quad(q) => b.quad_to(q.p1, q.p2),
                }
            }
            if s.closed {
                b.close_path();
            }
        }
        b
    }

    pub fn kinds(&self) -> Vec<NodeKind> {
        self.subpaths.iter().flat_map(|s| s.nodes.iter().map(|n| n.kind)).collect()
    }

    pub fn has_controls(&self) -> bool {
        self.subpaths.iter().flat_map(|s| &s.nodes).any(|n| n.c_in.is_some() || n.c_out.is_some())
    }

    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.subpaths.get(id.0)?.nodes.get(id.1)
    }

    fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.subpaths.get_mut(id.0)?.nodes.get_mut(id.1)
    }

    pub fn move_node(&mut self, id: NodeId, to: Point) {
        if let Some(n) = self.node_mut(id) {
            let d = to - n.p;
            n.p = to;
            n.c_in = n.c_in.map(|c| c + d);
            n.c_out = n.c_out.map(|c| c + d);
        }
    }

    /// Drag a control point. A smooth node keeps its other control in line (its
    /// length unchanged); `make_cusp` (Ctrl in the GUI) breaks the node into a cusp.
    pub fn move_control(&mut self, id: NodeId, outgoing: bool, to: Point, make_cusp: bool) {
        let Some(n) = self.node_mut(id) else { return };
        if make_cusp {
            n.kind = NodeKind::Cusp;
        }
        if outgoing {
            n.c_out = Some(to);
        } else {
            n.c_in = Some(to);
        }
        if n.kind == NodeKind::Smooth {
            let dir = to - n.p;
            if dir.hypot() > EPS {
                let other = if outgoing { &mut n.c_in } else { &mut n.c_out };
                if let Some(o) = other {
                    let len = (*o - n.p).hypot();
                    *o = n.p - dir.normalize() * len;
                }
            }
        }
    }

    /// Nearest point on any segment: (subpath, segment, t, distance).
    pub fn nearest_segment(&self, p: Point) -> Option<(usize, usize, f64, f64)> {
        let mut best: Option<(usize, usize, f64, f64)> = None;
        for (si, s) in self.subpaths.iter().enumerate() {
            for j in 0..s.segment_count() {
                let n = s.segment(j).nearest(p, 1e-6);
                let d = n.distance_sq.sqrt();
                if best.is_none_or(|b| d < b.3) {
                    best = Some((si, j, n.t, d));
                }
            }
        }
        best
    }

    /// Split segment `seg` of subpath `sub` at `t`, keeping the shape. Returns the new node.
    pub fn insert(&mut self, sub: usize, seg: usize, t: f64) -> Option<NodeId> {
        let s = self.subpaths.get_mut(sub)?;
        if seg >= s.segment_count() {
            return None;
        }
        let (a, b) = s.seg_ends(seg);
        let new = match s.segment(seg) {
            PathSeg::Cubic(c) => {
                let (l, r) = (c.subsegment(0.0..t), c.subsegment(t..1.0));
                s.nodes[a].c_out = Some(l.p1);
                s.nodes[b].c_in = Some(r.p2);
                Node { p: l.p3, c_in: Some(l.p2), c_out: Some(r.p1), kind: NodeKind::Smooth }
            }
            seg => Node::corner(seg.eval(t)),
        };
        let at = a + 1;
        s.nodes.insert(at, new);
        Some((sub, at))
    }

    /// Remove a node; refused if its subpath would be left with fewer than 2.
    pub fn delete(&mut self, id: NodeId) -> bool {
        match self.subpaths.get_mut(id.0) {
            Some(s) if s.nodes.len() > 2 && id.1 < s.nodes.len() => {
                s.nodes.remove(id.1);
                true
            }
            _ => false,
        }
    }

    /// Insert a copy of a node right after it (both start out on the same spot).
    pub fn duplicate(&mut self, id: NodeId) -> bool {
        let Some(n) = self.node(id).copied() else { return false };
        let s = &mut self.subpaths[id.0];
        // The copy takes over the outgoing control; the original keeps the incoming.
        s.nodes[id.1].c_out = None;
        s.nodes.insert(id.1 + 1, Node { c_in: None, ..n });
        true
    }

    /// Cut at a node. A closed subpath opens there; an open subpath splits into two.
    /// Returns false at the end of an open subpath (nothing to cut).
    pub fn cut(&mut self, id: NodeId) -> bool {
        let Some(s) = self.subpaths.get(id.0).cloned() else { return false };
        let i = id.1;
        if i >= s.nodes.len() {
            return false;
        }
        if s.closed {
            let mut nodes: Vec<Node> = s.nodes[i..].iter().chain(s.nodes[..i].iter()).copied().collect();
            let mut end = nodes[0];
            end.c_out = None;
            nodes[0].c_in = None;
            nodes.push(end);
            self.subpaths[id.0] = SubPath { nodes, closed: false };
            true
        } else if i == 0 || i + 1 >= s.nodes.len() {
            false
        } else {
            let mut left: Vec<Node> = s.nodes[..=i].to_vec();
            let mut right: Vec<Node> = s.nodes[i..].to_vec();
            left[i].c_out = None;
            right[0].c_in = None;
            self.subpaths[id.0] = SubPath { nodes: left, closed: false };
            self.subpaths.insert(id.0 + 1, SubPath { nodes: right, closed: false });
            true
        }
    }

    /// Smooth tool: give a node in-line controls a third of the way to its neighbours.
    pub fn smooth(&mut self, id: NodeId) {
        let Some(s) = self.subpaths.get(id.0) else { return };
        let n = s.nodes.len();
        if n < 2 || id.1 >= n {
            return;
        }
        let i = id.1;
        let prev = if i > 0 {
            Some(s.nodes[i - 1].p)
        } else if s.closed {
            Some(s.nodes[n - 1].p)
        } else {
            None
        };
        let next = if i + 1 < n {
            Some(s.nodes[i + 1].p)
        } else if s.closed {
            Some(s.nodes[0].p)
        } else {
            None
        };
        let p = s.nodes[i].p;
        let dir = match (prev, next) {
            (Some(a), Some(b)) => b - a,
            (None, Some(b)) => b - p,
            (Some(a), None) => p - a,
            (None, None) => return,
        };
        if dir.hypot() < EPS {
            return;
        }
        let u = dir.normalize();
        let node = &mut self.subpaths[id.0].nodes[i];
        node.c_in = prev.map(|a| p - u * ((p - a).hypot() / 3.0));
        node.c_out = next.map(|b| p + u * ((b - p).hypot() / 3.0));
        node.kind = NodeKind::Smooth;
    }

    /// Unsmooth tool: make a node a sharp corner by removing its control points.
    pub fn unsmooth(&mut self, id: NodeId) {
        if let Some(n) = self.node_mut(id) {
            n.c_in = None;
            n.c_out = None;
            n.kind = NodeKind::Cusp;
        }
    }

    pub fn node_ids(&self) -> Vec<NodeId> {
        self.subpaths.iter().enumerate().flat_map(|(si, s)| (0..s.nodes.len()).map(move |i| (si, i))).collect()
    }
}

// ---- symbols -----------------------------------------------------------------------

/// A draggable point of a symbol in Reshape mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Node(NodeId),
    ControlIn(NodeId),
    ControlOut(NodeId),
    /// Corner rounding of a rectangle.
    Corner,
    ArcStart,
    ArcEnd,
}

/// The editable path of a symbol, if it has one (lines, polylines, curves, freehand).
pub fn node_path(kind: &SymbolKind) -> Option<NodePath> {
    match kind {
        SymbolKind::Line { p0, p1 } => Some(NodePath::from_points(&[*p0, *p1], false)),
        SymbolKind::Polyline { points, closed } => Some(NodePath::from_points(points, *closed)),
        SymbolKind::Curve(c) => Some(NodePath::from_bez(&c.path, &c.nodes)),
        SymbolKind::Freehand { path } => Some(NodePath::from_bez(path, &[])),
        _ => None,
    }
}

/// Write an edited path back into the symbol, keeping its kind where possible: a
/// line or polyline that gains Bezier controls (or loses points) becomes a curve.
pub fn set_node_path(sym: &mut Symbol, np: NodePath) {
    let single = np.subpaths.len() == 1;
    let straight = !np.has_controls();
    let was_closed = sym.kind.is_closed();
    sym.kind = match &sym.kind {
        SymbolKind::Line { .. } | SymbolKind::Polyline { .. }
            if single && straight && np.subpaths[0].nodes.len() == 2 && !np.subpaths[0].closed =>
        {
            let n = &np.subpaths[0].nodes;
            SymbolKind::Line { p0: n[0].p, p1: n[1].p }
        }
        SymbolKind::Line { .. } | SymbolKind::Polyline { .. } if single && straight => {
            let s = &np.subpaths[0];
            SymbolKind::Polyline { points: s.nodes.iter().map(|n| n.p).collect(), closed: s.closed }
        }
        SymbolKind::Freehand { .. } if single && !np.subpaths[0].closed => SymbolKind::Freehand { path: np.to_bez() },
        SymbolKind::Curve(c) => {
            SymbolKind::Curve(Curve { path: np.to_bez(), nodes: np.kinds(), connected: c.connected, chain: c.chain })
        }
        _ => SymbolKind::Curve(Curve { path: np.to_bez(), nodes: np.kinds(), connected: false, chain: false }),
    };
    // Draw never fills open symbols.
    if was_closed && !sym.kind.is_closed() {
        sym.style.fill = Fill::None;
    }
}

/// Handles shown for a symbol. `bezier` adds the control points of curve nodes.
pub fn handles(kind: &SymbolKind, bezier: bool) -> Vec<(Handle, Point)> {
    let mut out = Vec::new();
    match kind {
        SymbolKind::Rect { rect, rx, .. } => {
            let r = rect.abs();
            out.push((Handle::Corner, Point::new(r.x0 + rx.max(0.0), r.y0)));
        }
        SymbolKind::Pie(a) | SymbolKind::Arc(a) => {
            out.push((Handle::ArcStart, a.start_point()));
            out.push((Handle::ArcEnd, a.end_point()));
        }
        k => {
            if let Some(np) = node_path(k) {
                for id in np.node_ids() {
                    let n = np.node(id).unwrap();
                    if bezier {
                        if let Some(c) = n.c_in {
                            out.push((Handle::ControlIn(id), c));
                        }
                        if let Some(c) = n.c_out {
                            out.push((Handle::ControlOut(id), c));
                        }
                    }
                    out.push((Handle::Node(id), n.p));
                }
            }
        }
    }
    out
}

/// Drag a handle to `to` (local coordinates).
pub fn drag_handle(sym: &mut Symbol, h: Handle, to: Point, make_cusp: bool) {
    match (&mut sym.kind, h) {
        (SymbolKind::Rect { rect, rx, ry }, Handle::Corner) => {
            let r = rect.abs();
            let rad = (to.x - r.x0).clamp(0.0, r.width().min(r.height()) / 2.0);
            *rx = rad;
            *ry = rad;
        }
        (SymbolKind::Pie(a) | SymbolKind::Arc(a), Handle::ArcStart | Handle::ArcEnd) => {
            let ang = crate::edit::ellipse_angle(a.center, a.rx, a.ry, to);
            let end = a.start_angle + a.sweep_angle;
            if h == Handle::ArcStart {
                a.start_angle = ang;
                a.sweep_angle = crate::edit::clockwise_sweep(ang, end);
            } else {
                a.sweep_angle = crate::edit::clockwise_sweep(a.start_angle, ang);
            }
        }
        (k, _) => {
            let Some(mut np) = node_path(k) else { return };
            match h {
                Handle::Node(id) => np.move_node(id, to),
                Handle::ControlIn(id) => np.move_control(id, false, to, make_cusp),
                Handle::ControlOut(id) => np.move_control(id, true, to, make_cusp),
                _ => return,
            }
            set_node_path(sym, np);
        }
    }
}

/// Add a point where `at` touches the outline (within `tol`). Returns its handle.
pub fn insert_point(sym: &mut Symbol, at: Point, tol: f64) -> Option<Handle> {
    let mut np = node_path(&sym.kind)?;
    let (si, seg, t, d) = np.nearest_segment(at)?;
    if d > tol || !(1e-3..=1.0 - 1e-3).contains(&t) {
        return None;
    }
    let id = np.insert(si, seg, t)?;
    set_node_path(sym, np);
    Some(Handle::Node(id))
}

pub fn delete_point(sym: &mut Symbol, id: NodeId) -> bool {
    let Some(mut np) = node_path(&sym.kind) else { return false };
    let ok = np.delete(id);
    if ok {
        set_node_path(sym, np);
    }
    ok
}

pub fn duplicate_point(sym: &mut Symbol, id: NodeId) -> bool {
    let Some(mut np) = node_path(&sym.kind) else { return false };
    let ok = np.duplicate(id);
    if ok {
        set_node_path(sym, np);
    }
    ok
}

/// Cut a symbol at a point. A closed symbol opens there (and loses its fill); an
/// open one is cut in two. Returns the symbols that replace it.
pub fn cut_at(sym: &Symbol, id: NodeId) -> Option<Vec<Symbol>> {
    let mut np = node_path(&sym.kind)?;
    let before = np.subpaths.len();
    if !np.cut(id) {
        return None;
    }
    if np.subpaths.len() > before && before == 1 {
        // An open single-path symbol: two separate symbols.
        let mut out = Vec::new();
        for sp in np.subpaths {
            let mut s = sym.clone();
            s.id = None;
            set_node_path(&mut s, NodePath { subpaths: vec![sp] });
            out.push(s);
        }
        out[0].id = sym.id.clone();
        Some(out)
    } else {
        let mut s = sym.clone();
        set_node_path(&mut s, np);
        Some(vec![s])
    }
}

/// Smooth or unsmooth one node, or every node when `id` is `None`.
pub fn set_smooth(sym: &mut Symbol, id: Option<NodeId>, smooth: bool) -> bool {
    let Some(mut np) = node_path(&sym.kind) else { return false };
    let ids = match id {
        Some(i) => vec![i],
        None => np.node_ids(),
    };
    if smooth {
        // Smooth from the original geometry so neighbours don't affect each other.
        let base = np.clone();
        for i in &ids {
            let mut one = base.clone();
            one.smooth(*i);
            if let Some(n) = one.node(*i).copied() {
                *np.node_mut(*i).unwrap() = n;
            }
        }
    } else {
        for i in &ids {
            np.unsmooth(*i);
        }
    }
    set_node_path(sym, np);
    true
}

// ---- Connect / Disconnect -----------------------------------------------------------

/// The page-space path of a symbol that Connect can use.
fn page_path(s: &Symbol) -> Option<NodePath> {
    match &s.kind {
        SymbolKind::Group(_) | SymbolKind::Text(_) | SymbolKind::Bitmap(_) => None,
        k => Some(NodePath::from_bez(&(s.transform * k.outline()?), &node_kinds(k))),
    }
}

fn node_kinds(k: &SymbolKind) -> Vec<NodeKind> {
    match k {
        SymbolKind::Curve(c) => c.nodes.clone(),
        _ => Vec::new(),
    }
}

/// Change > Arrange > Connect. Open symbols are joined end to nearest end into one
/// chain, which is closed and given `fill`; closed symbols are added as further
/// subpaths (holes, with even-odd filling). The result replaces the selection.
/// Groups, text and bitmaps are left alone.
pub fn connect(doc: &mut Document, sel: &[usize], fill: &Fill) -> Selection {
    let usable: Vec<usize> =
        sel.iter().copied().filter(|&i| doc.symbols.get(i).and_then(page_path).is_some()).collect();
    if usable.is_empty() {
        return sel.to_vec();
    }
    let mut open: Vec<SubPath> = Vec::new();
    let mut closed: Vec<SubPath> = Vec::new();
    for &i in &usable {
        for sp in page_path(&doc.symbols[i]).unwrap().subpaths {
            if sp.closed {
                closed.push(sp);
            } else if sp.nodes.len() >= 2 {
                open.push(sp);
            }
        }
    }

    let mut subpaths = Vec::new();
    let chain = !open.is_empty();
    if chain {
        let mut chain_sp = open.remove(0);
        while !open.is_empty() {
            let end = chain_sp.nodes.last().unwrap().p;
            let (k, reverse) = open
                .iter()
                .enumerate()
                .flat_map(|(k, sp)| {
                    [(k, false, (sp.nodes[0].p - end).hypot()), (k, true, (sp.nodes.last().unwrap().p - end).hypot())]
                })
                .min_by(|a, b| a.2.total_cmp(&b.2))
                .map(|(k, r, _)| (k, r))
                .unwrap();
            let mut next = open.remove(k);
            if reverse {
                next = next.reversed();
            }
            // Ends that meet become one point; otherwise a straight join.
            if (next.nodes[0].p - end).hypot() < 1e-6 {
                let first = next.nodes.remove(0);
                chain_sp.nodes.last_mut().unwrap().c_out = first.c_out;
            }
            chain_sp.nodes.extend(next.nodes);
        }
        // Close: merge the ends if they meet.
        if chain_sp.nodes.len() > 2 && (chain_sp.nodes[0].p - chain_sp.nodes.last().unwrap().p).hypot() < 1e-6 {
            let last = chain_sp.nodes.pop().unwrap();
            chain_sp.nodes[0].c_in = last.c_in;
        }
        chain_sp.closed = true;
        subpaths.push(chain_sp);
    }
    subpaths.extend(closed);

    let np = NodePath { subpaths };
    let mut style = doc.symbols[usable[0]].style.clone();
    if chain {
        style.fill = fill.clone();
    }
    if np.subpaths.len() > 1 {
        style.fill_rule = FillRule::EvenOdd;
    }
    let curve = Curve { path: np.to_bez(), nodes: np.kinds(), connected: true, chain };
    let new = Symbol { id: None, name: None, transform: Affine::IDENTITY, style, kind: SymbolKind::Curve(curve) };
    let pos = *usable.last().unwrap() + 1 - usable.len();
    crate::edit::delete(doc, &usable);
    doc.symbols.insert(pos, new);
    vec![pos]
}

/// Change > Arrange > Disconnect: split connected symbols into one symbol per
/// subpath. The chain of open symbols opens again and loses its fill.
pub fn disconnect(doc: &mut Document, sel: &[usize]) -> Selection {
    let mut out = Vec::new();
    let mut shift = 0usize;
    for &i in sel {
        let i = i + shift;
        let Some(SymbolKind::Curve(c)) = doc.symbols.get(i).map(|s| &s.kind) else {
            out.push(i);
            continue;
        };
        if !c.connected {
            out.push(i);
            continue;
        }
        let orig = doc.symbols.remove(i);
        let SymbolKind::Curve(c) = &orig.kind else { unreachable!() };
        let np = NodePath::from_bez(&c.path, &c.nodes);
        let mut pieces = Vec::new();
        for (k, mut sp) in np.subpaths.into_iter().enumerate() {
            let mut s = orig.clone();
            s.id = if k == 0 { orig.id.clone() } else { None };
            s.style.fill_rule = FillRule::NonZero;
            if k == 0 && c.chain {
                // Open where Connect closed it: the start point is repeated at the end.
                let mut end = sp.nodes[0];
                end.c_out = None;
                end.c_in = sp.nodes[0].c_in;
                sp.nodes[0].c_in = None;
                sp.nodes.push(end);
                sp.closed = false;
                s.style.fill = Fill::None;
            }
            let p = NodePath { subpaths: vec![sp] };
            s.kind = SymbolKind::Curve(Curve { path: p.to_bez(), nodes: p.kinds(), connected: false, chain: false });
            pieces.push(s);
        }
        let n = pieces.len();
        for (k, p) in pieces.into_iter().enumerate() {
            doc.symbols.insert(i + k, p);
            out.push(i + k);
        }
        shift += n.saturating_sub(1);
    }
    out
}

/// Rotation by `deg` (clockwise on screen) about `c`.
pub fn rotation_about(c: Point, deg: f64) -> Affine {
    Affine::translate(c.to_vec2()) * Affine::rotate(deg.to_radians()) * Affine::translate(-c.to_vec2())
}

/// Slant about `c`: `horizontal` shears x by y (tops lean right for positive
/// angles), otherwise y by x.
pub fn slant_about(c: Point, deg: f64, horizontal: bool) -> Affine {
    let k = deg.to_radians().tan();
    let m = if horizontal { Affine::skew(k, 0.0) } else { Affine::skew(0.0, k) };
    Affine::translate(c.to_vec2()) * m * Affine::translate(-c.to_vec2())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Color;
    use kurbo::{Rect, Shape};

    fn approx(a: Point, b: Point) -> bool {
        (a - b).hypot() < 1e-6
    }

    #[test]
    fn bez_round_trip_and_closing_merge() {
        let mut p = BezPath::new();
        p.move_to((0.0, 0.0));
        p.curve_to((10.0, -10.0), (20.0, -10.0), (30.0, 0.0));
        p.line_to((30.0, 30.0));
        p.curve_to((20.0, 40.0), (10.0, 40.0), (0.0, 0.0));
        p.close_path();
        p.move_to((50.0, 50.0));
        p.line_to((60.0, 60.0));
        let np = NodePath::from_bez(&p, &[]);
        assert_eq!(np.subpaths.len(), 2);
        // The closing point that repeats the start is merged into the first node.
        assert_eq!(np.subpaths[0].nodes.len(), 3);
        assert!(np.subpaths[0].closed);
        assert_eq!(np.subpaths[0].nodes[0].c_in, Some(Point::new(10.0, 40.0)));
        let back = np.to_bez();
        let again = NodePath::from_bez(&back, &np.kinds());
        assert_eq!(again, np);
        // Geometry unchanged.
        assert!((back.area() - p.area()).abs() < 1e-9);
    }

    #[test]
    fn smooth_curve_nodes_line_up_with_editor_nodes() {
        let pts = [Point::new(0.0, 0.0), Point::new(10.0, 10.0), Point::new(20.0, 0.0)];
        let c = crate::edit::smooth_curve(&pts, true);
        let np = NodePath::from_bez(&c.path, &c.nodes);
        assert_eq!(np.subpaths[0].nodes.len(), 3);
        assert_eq!(np.kinds(), c.nodes);
    }

    #[test]
    fn insert_keeps_shape() {
        let mut p = BezPath::new();
        p.move_to((0.0, 0.0));
        p.curve_to((0.0, 50.0), (100.0, 50.0), (100.0, 0.0));
        let mut np = NodePath::from_bez(&p, &[]);
        let before = np.subpaths[0].segment(0);
        let id = np.insert(0, 0, 0.5).unwrap();
        assert_eq!(id, (0, 1));
        assert_eq!(np.subpaths[0].nodes.len(), 3);
        for t in [0.1, 0.3, 0.45] {
            let a = before.eval(t);
            let b = np.subpaths[0].segment(0).eval(t / 0.5);
            assert!(approx(a, b), "{a:?} {b:?}");
        }
        assert!(approx(np.subpaths[0].nodes[1].p, before.eval(0.5)));
    }

    #[test]
    fn smooth_control_stays_in_line() {
        let mut np =
            NodePath::from_points(&[Point::new(0.0, 0.0), Point::new(10.0, 0.0), Point::new(20.0, 0.0)], false);
        np.smooth((0, 1));
        let n = np.node((0, 1)).unwrap();
        assert_eq!(n.kind, NodeKind::Smooth);
        assert!(approx(n.c_in.unwrap(), Point::new(10.0 - 10.0 / 3.0, 0.0)));
        np.move_control((0, 1), true, Point::new(10.0, 5.0), false);
        let n = np.node((0, 1)).unwrap();
        assert!(approx(n.c_in.unwrap(), Point::new(10.0, -10.0 / 3.0)));
        // Ctrl-drag: cusp, the other control stays put.
        np.move_control((0, 1), true, Point::new(15.0, 5.0), true);
        let n = np.node((0, 1)).unwrap();
        assert_eq!(n.kind, NodeKind::Cusp);
        assert!(approx(n.c_in.unwrap(), Point::new(10.0, -10.0 / 3.0)));
        np.unsmooth((0, 1));
        assert_eq!(np.node((0, 1)).unwrap().c_out, None);
    }

    #[test]
    fn cut_open_and_closed() {
        let mut np = NodePath::from_points(&[Point::new(0.0, 0.0), Point::new(1.0, 0.0), Point::new(2.0, 0.0)], false);
        assert!(!np.cut((0, 0)));
        assert!(np.cut((0, 1)));
        assert_eq!(np.subpaths.len(), 2);
        assert_eq!(np.subpaths[1].nodes[0].p, Point::new(1.0, 0.0));
        let mut sq = NodePath::from_points(
            &[Point::new(0.0, 0.0), Point::new(1.0, 0.0), Point::new(1.0, 1.0), Point::new(0.0, 1.0)],
            true,
        );
        assert!(sq.cut((0, 2)));
        let s = &sq.subpaths[0];
        assert!(!s.closed);
        let pts: Vec<Point> = s.nodes.iter().map(|n| n.p).collect();
        assert_eq!(
            pts,
            vec![
                Point::new(1.0, 1.0),
                Point::new(0.0, 1.0),
                Point::new(0.0, 0.0),
                Point::new(1.0, 0.0),
                Point::new(1.0, 1.0)
            ]
        );
    }

    #[test]
    fn symbol_reshape_keeps_kinds() {
        let mut poly = Symbol::new(SymbolKind::Polyline {
            points: vec![Point::new(0.0, 0.0), Point::new(10.0, 0.0), Point::new(10.0, 10.0)],
            closed: true,
        });
        poly.style.fill = Fill::Solid(Color::BLACK);
        drag_handle(&mut poly, Handle::Node((0, 2)), Point::new(20.0, 20.0), false);
        assert!(matches!(&poly.kind, SymbolKind::Polyline { points, .. } if points[2] == Point::new(20.0, 20.0)));
        let h = insert_point(&mut poly, Point::new(5.0, 0.2), 1.0).unwrap();
        assert_eq!(h, Handle::Node((0, 1)));
        assert!(matches!(&poly.kind, SymbolKind::Polyline { points, .. } if points.len() == 4));
        // Smoothing turns it into a curve.
        assert!(set_smooth(&mut poly, Some((0, 1)), true));
        assert!(matches!(poly.kind, SymbolKind::Curve(_)));
        // Cutting a closed symbol opens it and drops the fill.
        let out = cut_at(&poly, (0, 0)).unwrap();
        assert_eq!(out.len(), 1);
        assert!(!out[0].kind.is_closed());
        assert_eq!(out[0].style.fill, Fill::None);
        // Lines: dragging an end keeps it a line; a cut in the middle needs 3 points.
        let mut line = Symbol::new(SymbolKind::Line { p0: Point::new(0.0, 0.0), p1: Point::new(10.0, 0.0) });
        drag_handle(&mut line, Handle::Node((0, 1)), Point::new(10.0, 10.0), false);
        assert_eq!(line.kind, SymbolKind::Line { p0: Point::new(0.0, 0.0), p1: Point::new(10.0, 10.0) });
        assert!(insert_point(&mut line, Point::new(5.0, 5.0), 1.0).is_some());
        assert!(matches!(&line.kind, SymbolKind::Polyline { points, closed: false } if points.len() == 3));
        let two = cut_at(&line, (0, 1)).unwrap();
        assert_eq!(two.len(), 2);
        assert!(two.iter().all(|s| matches!(s.kind, SymbolKind::Line { .. })));
    }

    #[test]
    fn rect_corner_and_arc_handles() {
        let mut r = Symbol::new(SymbolKind::Rect { rect: Rect::new(0.0, 0.0, 100.0, 40.0), rx: 0.0, ry: 0.0 });
        drag_handle(&mut r, Handle::Corner, Point::new(15.0, 3.0), false);
        assert_eq!(r.kind, SymbolKind::Rect { rect: Rect::new(0.0, 0.0, 100.0, 40.0), rx: 15.0, ry: 15.0 });
        drag_handle(&mut r, Handle::Corner, Point::new(90.0, 3.0), false);
        assert!(matches!(r.kind, SymbolKind::Rect { rx, .. } if rx == 20.0));
        let a = EllipticArc { center: Point::ORIGIN, rx: 10.0, ry: 10.0, start_angle: 0.0, sweep_angle: 90.0 };
        let mut pie = Symbol::new(SymbolKind::Pie(a));
        drag_handle(&mut pie, Handle::ArcEnd, Point::new(-10.0, 0.0), false);
        assert!(matches!(pie.kind, SymbolKind::Pie(a) if (a.sweep_angle - 180.0).abs() < 1e-9));
        drag_handle(&mut pie, Handle::ArcStart, Point::new(0.0, -10.0), false);
        // Start at -90 (12 o'clock), end still at 180 (9 o'clock): 270 clockwise.
        assert!(
            matches!(pie.kind, SymbolKind::Pie(a) if (a.start_angle + 90.0).abs() < 1e-9 && (a.sweep_angle - 270.0).abs() < 1e-9)
        );
    }

    #[test]
    fn connect_chains_nearest_ends_and_disconnect_reverses() {
        let mut doc = Document::default();
        let line = |a: (f64, f64), b: (f64, f64)| {
            Symbol::new(SymbolKind::Line { p0: Point::new(a.0, a.1), p1: Point::new(b.0, b.1) })
        };
        // Three sides of a square, out of order and with one reversed, with a gap.
        doc.symbols.push(line((0.0, 0.0), (10.0, 0.0)));
        doc.symbols.push(line((10.0, 10.0), (0.0, 10.0)));
        doc.symbols.push(line((10.0, 10.0), (10.0, 0.5)).with_transform(Affine::IDENTITY));
        let hole = Symbol::new(SymbolKind::Rect { rect: Rect::new(3.0, 3.0, 6.0, 6.0), rx: 0.0, ry: 0.0 });
        doc.symbols.push(hole);
        let fill = Fill::Solid(Color::rgb(1, 2, 3));
        let sel = connect(&mut doc, &[0, 1, 2, 3], &fill);
        assert_eq!(sel, vec![0]);
        assert_eq!(doc.symbols.len(), 1);
        let s = &doc.symbols[0];
        assert_eq!(s.style.fill, fill);
        assert_eq!(s.style.fill_rule, FillRule::EvenOdd);
        let SymbolKind::Curve(c) = &s.kind else { panic!() };
        assert!(c.connected && c.chain);
        let np = NodePath::from_bez(&c.path, &c.nodes);
        assert_eq!(np.subpaths.len(), 2);
        let chain: Vec<Point> = np.subpaths[0].nodes.iter().map(|n| n.p).collect();
        // 0,0 -> 10,0, then the nearest end (10,0.5) of the third line, then 10,10
        // shared with the second line, then 0,10. Closed back to 0,0.
        assert_eq!(
            chain,
            vec![
                Point::new(0.0, 0.0),
                Point::new(10.0, 0.0),
                Point::new(10.0, 0.5),
                Point::new(10.0, 10.0),
                Point::new(0.0, 10.0)
            ]
        );
        // Inside the square but outside the hole is filled; inside the hole isn't.
        assert!(crate::edit::symbol_hit(s, Affine::IDENTITY, Point::new(1.0, 1.0), 0.1));
        assert!(!crate::edit::symbol_hit(s, Affine::IDENTITY, Point::new(4.5, 4.5), 0.1));

        let sel = disconnect(&mut doc, &[0]);
        assert_eq!(sel, vec![0, 1]);
        assert!(!doc.symbols[0].kind.is_closed());
        assert_eq!(doc.symbols[0].style.fill, Fill::None);
        assert!(doc.symbols[1].kind.is_closed());
        assert_eq!(doc.symbols[1].style.fill, fill);
        let SymbolKind::Curve(c0) = &doc.symbols[0].kind else { panic!() };
        let first = c0.path.elements().first().unwrap().end_point().unwrap();
        let last = c0.path.elements().last().unwrap().end_point().unwrap();
        assert_eq!((first, last), (Point::new(0.0, 0.0), Point::new(0.0, 0.0)));
    }

    #[test]
    fn connect_single_open_symbol_closes_it() {
        let mut doc = Document::default();
        doc.symbols.push(Symbol::new(SymbolKind::Arc(EllipticArc {
            center: Point::ORIGIN,
            rx: 10.0,
            ry: 10.0,
            start_angle: 0.0,
            sweep_angle: 180.0,
        })));
        connect(&mut doc, &[0], &Fill::Solid(Color::BLACK));
        assert!(doc.symbols[0].kind.is_closed());
        assert!(crate::edit::symbol_hit(&doc.symbols[0], Affine::IDENTITY, Point::new(0.0, 5.0), 0.1));
    }

    #[test]
    fn rotate_and_slant() {
        let c = Point::new(10.0, 10.0);
        let r = rotation_about(c, 90.0);
        assert!(approx(r * Point::new(20.0, 10.0), Point::new(10.0, 20.0)));
        let s = slant_about(c, 45.0, true);
        assert!(approx(s * Point::new(10.0, 0.0), Point::new(0.0, 0.0)));
        assert!(approx(s * c, c));
    }
}
