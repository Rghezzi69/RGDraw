//! Snapping and alignment guides while drawing, moving, resizing and reshaping.
//! Order of precedence: a point on another symbol or the page (within the
//! snapping radius), then alignment guides, then the grid, then whole pixels.

use super::{Editor, Handle};
use crate::assist::Assist;
use rgdraw_core::guides::Guides;
use rgdraw_core::kurbo::{Point, Rect, Vec2};
use rgdraw_core::snap::{self, Snapper};
use rgdraw_core::Document;

/// Snap and guide targets, rebuilt when the drawing or the settings change (but
/// not during a drag: moving the selection changes the drawing every frame, and
/// what is moving is left out of the targets anyway).
pub(super) struct Targets {
    revision: u64,
    exclude: Vec<usize>,
    assist: Assist,
    snapper: Snapper,
    guides: Guides,
}

fn grid(doc: &Document) -> Option<f64> {
    doc.rulers.snap.then_some(doc.rulers.grid_spacing)
}

impl Editor {
    fn targets(&mut self, doc: &Document, exclude: &[usize]) -> &Targets {
        let fresh = self.targets.as_ref().is_some_and(|t| {
            t.exclude == exclude && t.assist == self.assist && (t.revision == self.revision || !self.is_idle())
        });
        if !fresh {
            self.targets = Some(Targets {
                revision: self.revision,
                exclude: exclude.to_vec(),
                assist: self.assist,
                snapper: Snapper::new(doc, exclude, self.assist.snap),
                guides: Guides::new(doc, exclude, self.assist.guides),
            });
        }
        self.targets.as_ref().expect("just built")
    }

    /// Snapping radius in page px.
    fn snap_tol(&self) -> f64 {
        self.assist.snap.radius / self.zoom
    }

    /// Drawing, text and reshaping: where the pointer at `p` lands. `anchor` is
    /// where the shape or line being drawn starts.
    pub(super) fn snap_draw(&mut self, doc: &Document, p: Point, anchor: Option<Point>, exclude: &[usize]) -> Point {
        let tol = self.snap_tol();
        let pixels = self.assist.snap.pixels;
        let t = self.targets(doc, exclude);
        if let Some(s) = t.snapper.find(p, anchor, tol) {
            self.hit = Some(s);
            return s.point;
        }
        let fit = t.guides.fit_point(p, anchor, tol);
        let q = p + Vec2::new(fit.dx.unwrap_or(0.0), fit.dy.unwrap_or(0.0));
        let (x, y) = snap::snap_axes(q, (fit.dx.is_none(), fit.dy.is_none()), grid(doc), pixels);
        self.marks.extend(fit.marks);
        Point::new(x, y)
    }

    /// The point a move carries along: the selection's own snap point nearest
    /// where the drag began (a corner, a midpoint...), or the grab point itself.
    pub(super) fn move_handle(&self, doc: &Document, grab: Point) -> Point {
        if !(self.assist.snap.objects || self.assist.snap.page) {
            return grab;
        }
        let own = Snapper::of(doc, &self.selection, self.assist.snap.modes);
        own.find(grab, None, self.snap_tol()).map_or(grab, |s| s.point)
    }

    /// Moving: the offset to apply, given the raw pointer offset. `boxes` are the
    /// selected symbols' bounds when the drag began.
    pub(super) fn snap_move(
        &mut self,
        doc: &Document,
        boxes: &[Rect],
        start_bounds: Rect,
        handle: Point,
        raw: Vec2,
    ) -> Vec2 {
        let tol = self.snap_tol();
        let pixels = self.assist.snap.pixels;
        let sel = self.selection.clone();
        let t = self.targets(doc, &sel);
        if let Some(s) = t.snapper.find(handle + raw, None, tol) {
            self.hit = Some(s);
            return s.point - handle;
        }
        let moved: Vec<Rect> = boxes.iter().map(|b| *b + raw).collect();
        let fit = t.guides.fit_move(&moved, tol);
        let want = raw + Vec2::new(fit.dx.unwrap_or(0.0), fit.dy.unwrap_or(0.0));
        // The grid takes the top-left corner, as Draw's Snap to Ruler did.
        let o = start_bounds.origin() + want;
        let (x, y) = snap::snap_axes(o, (fit.dx.is_none(), fit.dy.is_none()), grid(doc), pixels);
        self.marks.extend(fit.marks);
        Point::new(x, y) - start_bounds.origin()
    }

    /// Resizing with `handle`: where the dragged handle lands.
    pub(super) fn snap_resize(&mut self, doc: &Document, p: Point, start: Rect, handle: Handle) -> Point {
        let tol = self.snap_tol();
        let pixels = self.assist.snap.pixels;
        let sel = self.selection.clone();
        let t = self.targets(doc, &sel);
        if let Some(s) = t.snapper.find(p, None, tol) {
            self.hit = Some(s);
            return s.point;
        }
        let (fx, fy) = handle.frac();
        let side = |f: f64| {
            if f == 0.0 {
                Some(false)
            } else if f == 1.0 {
                Some(true)
            } else {
                None
            }
        };
        let (mx, my) = (side(fx), side(fy));
        let mut r = start;
        match mx {
            Some(false) => r.x0 = p.x,
            Some(true) => r.x1 = p.x,
            None => {}
        }
        match my {
            Some(false) => r.y0 = p.y,
            Some(true) => r.y1 = p.y,
            None => {}
        }
        let fit = t.guides.fit_resize(r, mx, my, tol);
        let q = p + Vec2::new(fit.dx.unwrap_or(0.0), fit.dy.unwrap_or(0.0));
        let (x, y) = snap::snap_axes(q, (fit.dx.is_none(), fit.dy.is_none()), grid(doc), pixels);
        self.marks.extend(fit.marks);
        Point::new(x, y)
    }
}
