//! Mouse interaction on the canvas for the Select and Draw tools: picking,
//! rubber-band selection, moving, resizing with handles, and drawing new symbols.

mod pointer;
mod snapping;
mod text_tool;

pub use pointer::is_reshape_tool;

use crate::assist::Assist;
use crate::canvas::Canvas;
use crate::tools::Tool;
use eframe::egui::{self, vec2, Color32, CursorIcon, Painter, PointerButton, Pos2, Stroke};
use rgdraw_core::edit::{self, DragShape, History, Selection, UndoMode};
use rgdraw_core::kurbo::{self, Affine, BezPath, Point, Rect, Vec2};
use rgdraw_core::model::*;
use rgdraw_core::Document;

/// Handle positions around the selection, clockwise from top-left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

impl Handle {
    const ALL: [Handle; 8] = [
        Handle::TopLeft,
        Handle::Top,
        Handle::TopRight,
        Handle::Right,
        Handle::BottomRight,
        Handle::Bottom,
        Handle::BottomLeft,
        Handle::Left,
    ];

    /// Position as fractions of the bounds (0, 0.5 or 1 on each axis).
    fn frac(self) -> (f64, f64) {
        match self {
            Handle::TopLeft => (0.0, 0.0),
            Handle::Top => (0.5, 0.0),
            Handle::TopRight => (1.0, 0.0),
            Handle::Right => (1.0, 0.5),
            Handle::BottomRight => (1.0, 1.0),
            Handle::Bottom => (0.5, 1.0),
            Handle::BottomLeft => (0.0, 1.0),
            Handle::Left => (0.0, 0.5),
        }
    }

    fn point(self, r: Rect) -> Point {
        let (fx, fy) = self.frac();
        Point::new(r.x0 + fx * r.width(), r.y0 + fy * r.height())
    }

    fn cursor(self) -> CursorIcon {
        match self {
            Handle::TopLeft | Handle::BottomRight => CursorIcon::ResizeNwSe,
            Handle::TopRight | Handle::BottomLeft => CursorIcon::ResizeNeSw,
            Handle::Top | Handle::Bottom => CursorIcon::ResizeVertical,
            Handle::Left | Handle::Right => CursorIcon::ResizeHorizontal,
        }
    }
}

enum Mode {
    Idle,
    /// Typing into a text symbol; `caret` is a byte offset in its lines joined by
    /// '\n'. The selected text runs from `anchor` to `caret` (none if equal).
    EditingText {
        sym: usize,
        caret: usize,
        anchor: usize,
        recorded: bool,
    },
    /// Text tool drag: the paragraph box being drawn.
    TextBox {
        start: Point,
        now: Point,
    },
    Rotating {
        center: Point,
        start: Point,
        originals: Vec<(usize, Affine)>,
        recorded: bool,
    },
    Slanting {
        center: Point,
        start: Point,
        half: Vec2,
        /// Decided by the first movement: true = lean sideways.
        axis: Option<bool>,
        originals: Vec<(usize, Affine)>,
        recorded: bool,
    },
    Reshaping {
        sym: usize,
        handle: rgdraw_core::reshape::Handle,
        recorded: bool,
    },
    /// `grab` is where the drag began, in page px: measuring from it keeps the
    /// symbols under the pointer even while auto scroll moves the view.
    Moving {
        start_bounds: Rect,
        grab: Point,
        applied: Vec2,
        recorded: bool,
        /// The point carried along for snapping (see `move_handle`).
        handle: Point,
        /// Each selected symbol's bounds at the start, for alignment guides.
        boxes: Vec<Rect>,
    },
    Resizing {
        handle: Handle,
        start: Rect,
        originals: Vec<(usize, Affine)>,
        recorded: bool,
    },
    RubberBand {
        start: Point,
        now: Point,
        add: bool,
    },
    Dragging {
        shape: DragShape,
        start: Point,
        now: Point,
    },
    /// Polyline or curve: points placed one click at a time.
    Points {
        tool: Tool,
        points: Vec<Point>,
    },
    Freehand {
        samples: Vec<Point>,
    },
    /// Pie or arc after its ellipse was dragged: two clicks set the angles.
    Angles {
        tool: Tool,
        center: Point,
        rx: f64,
        ry: f64,
        start: Option<f64>,
    },
}

/// What a frame of interaction changed, for the app to act on.
#[derive(Default)]
pub struct Outcome {
    /// The document changed (needs a re-render and marks it unsaved).
    pub changed: bool,
    pub status: Option<String>,
    /// Switch to this tool (keeping what the editor is doing): double-clicking
    /// text with the Select tool edits it with the Text tool.
    pub tool: Option<Tool>,
}

pub struct Editor {
    pub selection: Selection,
    pub history: History,
    pub clipboard: Vec<rgdraw_core::model::Symbol>,
    mode: Mode,
    /// Last click (screen position, time) for our own double-click test: egui's
    /// counts two quick clicks anywhere, which ends a polyline too early.
    /// Also counts clicks in a row on text (word, then all).
    last_click: Option<(Pos2, f64, u32)>,
    /// A drag is selecting text.
    text_drag: bool,
    /// Point picked in a Reshape tool (for Del, Ins and the right-click menu).
    point_sel: Option<(usize, rgdraw_core::reshape::Handle)>,
    /// Snapping and guide settings, and the drawing's revision (set by the app).
    pub assist: Assist,
    pub revision: u64,
    zoom: f64,
    targets: Option<snapping::Targets>,
    /// This frame's guides and snap mark.
    marks: Vec<rgdraw_core::guides::Mark>,
    hit: Option<rgdraw_core::snap::Snap>,
    /// Where the pointer would land, for previews while placing points.
    hover: Option<Point>,
}

impl Editor {
    pub fn new(undo: UndoMode) -> Self {
        Editor {
            selection: Vec::new(),
            history: History::new(undo),
            clipboard: Vec::new(),
            mode: Mode::Idle,
            last_click: None,
            text_drag: false,
            point_sel: None,
            assist: Assist::default(),
            revision: 0,
            zoom: 1.0,
            targets: None,
            marks: Vec::new(),
            hit: None,
            hover: None,
        }
    }

    /// After New or Open: selection and undo history don't carry over.
    pub fn reset(&mut self) {
        self.point_sel = None;
        self.selection.clear();
        self.history.clear();
        self.mode = Mode::Idle;
    }

    pub fn is_idle(&self) -> bool {
        matches!(self.mode, Mode::Idle)
    }

    /// Esc: abandon whatever is in progress, or drop the selection.
    pub fn cancel(&mut self) -> bool {
        if self.is_idle() {
            let had = !self.selection.is_empty();
            self.selection.clear();
            had
        } else {
            self.mode = Mode::Idle;
            true
        }
    }

    /// Switching tools ends any half-made symbol.
    pub fn tool_changed(&mut self) {
        self.mode = Mode::Idle;
        self.point_sel = None;
    }

    /// Enter: finish a polyline or curve.
    pub fn finish(&mut self, doc: &mut Document, style: &Style) -> Outcome {
        let mut out = Outcome::default();
        if let Mode::Points { tool, points } = std::mem::replace(&mut self.mode, Mode::Idle) {
            self.make_points_symbol(doc, style, tool, points, false, &mut out);
        }
        out
    }

    /// Backspace while placing points removes the last one. Returns false if not
    /// placing points (so the key can mean Delete instead).
    pub fn remove_last_point(&mut self) -> bool {
        if let Mode::Points { points, .. } = &mut self.mode {
            points.pop();
            if points.is_empty() {
                self.mode = Mode::Idle;
            }
            true
        } else {
            false
        }
    }

    fn add_symbol(&mut self, doc: &mut Document, mut s: rgdraw_core::model::Symbol, out: &mut Outcome) {
        // As in Draw, open symbols are never filled (Connect closes and fills them).
        if !s.kind.is_closed() {
            s.style.fill = Fill::None;
        }
        out.status = Some(format!("{} added", s.kind.kind_name()));
        self.history.record(doc, &self.selection);
        doc.symbols.push(s);
        self.selection = vec![doc.symbols.len() - 1];
        out.changed = true;
    }

    fn make_points_symbol(
        &mut self,
        doc: &mut Document,
        style: &Style,
        tool: Tool,
        mut points: Vec<Point>,
        closed: bool,
        out: &mut Outcome,
    ) {
        points.dedup_by(|a, b| (*a - *b).hypot() < 0.01);
        if points.len() < 2 {
            return;
        }
        let kind = if tool == Tool::Curve {
            SymbolKind::Curve(edit::smooth_curve(&points, closed))
        } else {
            SymbolKind::Polyline { points, closed }
        };
        self.add_symbol(doc, rgdraw_core::model::Symbol::new(kind).with_style(style.clone()), out);
    }

    /// Handle canvas input for the current tool.
    #[allow(clippy::too_many_arguments)]
    pub fn interact(
        &mut self,
        ui: &egui::Ui,
        resp: &egui::Response,
        canvas: &mut Canvas,
        doc: &mut Document,
        tool: Tool,
        style: &Style,
        font: &Font,
        align: TextAlign,
        handle_size: f32,
        auto_scroll: bool,
    ) -> Outcome {
        let mut out = Outcome::default();
        let ctx = ui.ctx();
        let mods = ui.input(|i| i.modifiers);
        let pointer = ui.input(|i| i.pointer.latest_pos()).or(resp.hover_pos());
        let press = ui.input(|i| i.pointer.press_origin());
        let zoom = canvas.view.zoom as f64;
        let tol = 4.0 / zoom;
        self.zoom = zoom;
        self.marks.clear();
        self.hit = None;
        self.hover = None;

        let dragging_now = resp.dragged_by(PointerButton::Primary);
        if dragging_now && auto_scroll && !self.is_idle() {
            if let Some(p) = pointer {
                canvas.auto_scroll(ctx, p);
            }
        }
        let page = pointer.map(|p| canvas.to_page(p));

        match tool {
            Tool::Select => {
                if !self.edit_text_on_double_click(ui, resp, doc, page, tol, &mut out) {
                    self.select_tool(resp, canvas, doc, mods, press, page, tol, handle_size, &mut out)
                }
            }
            Tool::Line | Tool::Rectangle | Tool::RoundRect | Tool::Ellipse | Tool::Pie | Tool::Arc => {
                let shape = match tool {
                    Tool::Line => DragShape::Line,
                    Tool::Rectangle => DragShape::Rect,
                    Tool::RoundRect => DragShape::RoundRect,
                    _ => DragShape::Ellipse,
                };
                if let Mode::Angles { tool: t, center, rx, ry, start } = self.mode {
                    if resp.clicked() {
                        if let Some(p) = page {
                            let a = edit::ellipse_angle(center, rx, ry, p);
                            match start {
                                None => self.mode = Mode::Angles { tool: t, center, rx, ry, start: Some(a) },
                                Some(s) => {
                                    let arc = EllipticArc {
                                        center,
                                        rx,
                                        ry,
                                        start_angle: s,
                                        sweep_angle: edit::clockwise_sweep(s, a),
                                    };
                                    let kind = if t == Tool::Pie { SymbolKind::Pie(arc) } else { SymbolKind::Arc(arc) };
                                    self.mode = Mode::Idle;
                                    self.add_symbol(
                                        doc,
                                        rgdraw_core::model::Symbol::new(kind).with_style(style.clone()),
                                        &mut out,
                                    );
                                }
                            }
                        }
                    }
                    if let Mode::Angles { start, .. } = self.mode {
                        out.status = Some(match start {
                            None => "Click to set where the edge starts".into(),
                            Some(_) => "Click to set where it ends (clockwise)".into(),
                        });
                    }
                } else if resp.drag_started_by(PointerButton::Primary) {
                    if let Some(p) = press {
                        let s = self.snap_draw(doc, canvas.to_page(p), None, &[]);
                        self.mode = Mode::Dragging { shape, start: s, now: s };
                    }
                } else if let Mode::Dragging { start, .. } = self.mode {
                    let snapped_now = page.map(|p| self.snap_draw(doc, p, Some(start), &[]));
                    let Mode::Dragging { start, now, .. } = &mut self.mode else { unreachable!() };
                    if let Some(q) = snapped_now {
                        *now = q;
                    }
                    let r = Rect::from_points(*start, *now);
                    out.status = Some(size_status(r, doc.rulers.units));
                    if resp.drag_stopped() {
                        let (start, now) = (*start, *now);
                        self.mode = Mode::Idle;
                        if let Some(kind) = edit::shape_from_drag(shape, start, now, mods.ctrl) {
                            match (tool, kind) {
                                (Tool::Pie | Tool::Arc, SymbolKind::Ellipse { center, rx, ry }) => {
                                    self.mode = Mode::Angles { tool, center, rx, ry, start: None };
                                    out.status = Some("Click to set where the edge starts".into());
                                }
                                (_, kind) => self.add_symbol(
                                    doc,
                                    rgdraw_core::model::Symbol::new(kind).with_style(style.clone()),
                                    &mut out,
                                ),
                            }
                        }
                    }
                }
            }
            Tool::Polyline | Tool::Curve => {
                let now = ui.input(|i| i.time);
                let is_double = resp.clicked()
                    && match (self.last_click, pointer) {
                        (Some((lp, lt, _)), Some(p)) => now - lt < 0.4 && (p - lp).length() < 5.0,
                        _ => false,
                    };
                if resp.clicked() {
                    self.last_click = if is_double { None } else { pointer.map(|p| (p, now, 1)) };
                }
                if is_double {
                    if let Mode::Points { tool, points } = std::mem::replace(&mut self.mode, Mode::Idle) {
                        self.make_points_symbol(doc, style, tool, points, false, &mut out);
                    }
                } else if resp.clicked() || resp.drag_stopped() {
                    let last = match &self.mode {
                        Mode::Points { points, .. } => points.last().copied(),
                        _ => None,
                    };
                    // Press-drag-release draws the first segment directly.
                    let first = match (&self.mode, resp.drag_stopped(), press) {
                        (Mode::Points { .. }, ..) | (_, false, _) | (_, _, None) => None,
                        (_, true, Some(s)) => Some(self.snap_draw(doc, canvas.to_page(s), None, &[])),
                    };
                    let anchor = last.or(first);
                    if let Some(raw) = page.map(|p| self.snap_draw(doc, p, anchor, &[])) {
                        // Ctrl: Polyline segments in 45° steps, as with the Line tool.
                        let p = match anchor {
                            Some(a) if mods.ctrl && tool == Tool::Polyline => edit::constrain_45(a, raw),
                            _ => raw,
                        };
                        match &mut self.mode {
                            Mode::Points { points, .. } => {
                                // Closing goes by where the pointer is, not the constrained point.
                                let closes = points.len() >= 3 && (points[0] - raw).hypot() <= tol * 1.5;
                                if closes {
                                    if let Mode::Points { tool, points } = std::mem::replace(&mut self.mode, Mode::Idle)
                                    {
                                        self.make_points_symbol(doc, style, tool, points, true, &mut out);
                                    }
                                } else if points.last().is_none_or(|l| (*l - p).hypot() > tol) {
                                    points.push(p);
                                }
                            }
                            _ => {
                                let mut points = vec![p];
                                if let Some(f) = first {
                                    points.insert(0, f);
                                }
                                self.mode = Mode::Points { tool, points };
                            }
                        }
                    }
                }
                if let (Mode::Points { points, .. }, None) = (&self.mode, &out.status) {
                    out.status = Some(format!(
                        "{} points. Click to add, double-click or Enter to finish, click the first point to close, Backspace to undo a point",
                        points.len()
                    ));
                }
            }
            Tool::Freehand => {
                if resp.drag_started_by(PointerButton::Primary) {
                    if let Some(p) = press {
                        self.mode = Mode::Freehand { samples: vec![canvas.to_page(p)] };
                    }
                }
                if let Mode::Freehand { samples } = &mut self.mode {
                    if let Some(p) = page {
                        if samples.last().is_none_or(|l| (*l - p).hypot() * zoom >= 1.5) {
                            samples.push(p);
                        }
                    }
                    if resp.drag_stopped() {
                        let samples = std::mem::take(samples);
                        self.mode = Mode::Idle;
                        if let Some(path) = edit::freehand_path(&samples, 1.0 / zoom) {
                            let s = rgdraw_core::model::Symbol::new(SymbolKind::Freehand { path })
                                .with_style(style.clone());
                            self.add_symbol(doc, s, &mut out);
                        }
                    }
                }
            }
            Tool::Text => {
                let press_page = press.map(|p| canvas.to_page(p));
                self.text_tool(ui, resp, doc, press_page, page, mods, tol, style, font, align, &mut out)
            }
            Tool::Rotate | Tool::Slant => {
                self.transform_tool(resp, canvas, doc, tool, mods, press, page, tol, &mut out)
            }
            t if is_reshape_tool(t) => {
                self.reshape_tool(resp, canvas, doc, tool, mods, pointer, press, page, tol, &mut out)
            }
            t => {
                if resp.clicked() || resp.drag_started() {
                    out.status = t.phase_note().map(str::to_owned);
                }
            }
        }
        // Show where a click would land.
        let drawing = matches!(
            tool,
            Tool::Line
                | Tool::Rectangle
                | Tool::RoundRect
                | Tool::Ellipse
                | Tool::Pie
                | Tool::Arc
                | Tool::Polyline
                | Tool::Curve
                | Tool::Text
        );
        if drawing && resp.hovered() && self.hit.is_none() && self.marks.is_empty() {
            let anchor = match &self.mode {
                Mode::Idle => Some(None),
                Mode::Points { points, .. } => Some(points.last().copied()),
                _ => None,
            };
            if let (Some(anchor), Some(p)) = (anchor, page) {
                let mut h = self.snap_draw(doc, p, anchor, &[]);
                if let (Some(a), true) = (anchor, mods.ctrl && tool == Tool::Polyline) {
                    let c = edit::constrain_45(a, h);
                    if (c - h).hypot() > 1e-9 {
                        // The constrained point isn't the one snapped to.
                        self.hit = None;
                        self.marks.clear();
                    }
                    h = c;
                }
                self.hover = Some(h);
            }
        }

        // A reshape point stays picked only while its symbol is the selection.
        if self.point_sel.is_some_and(|(i, _)| self.selection != [i]) {
            self.point_sel = None;
        }

        // Cursor.
        if resp.hovered() {
            let icon = match (&self.mode, tool) {
                (Mode::Moving { .. } | Mode::Rotating { .. } | Mode::Slanting { .. } | Mode::Reshaping { .. }, _) => {
                    CursorIcon::Grabbing
                }
                (_, t)
                    if is_reshape_tool(t)
                        && pointer.is_some_and(|p| {
                            self.reshape_handle_at(doc, canvas, p, t == Tool::ReshapeBezier).is_some()
                        }) =>
                {
                    CursorIcon::PointingHand
                }
                (Mode::Resizing { handle, .. }, _) => handle.cursor(),
                (_, Tool::Select) => match pointer {
                    Some(p) => match self.handle_at(doc, canvas, p, handle_size) {
                        Some(h) => h.cursor(),
                        None if page
                            .and_then(|q| edit::hit_test(doc, q, tol))
                            .is_some_and(|i| self.selection.contains(&i)) =>
                        {
                            CursorIcon::Move
                        }
                        None => CursorIcon::Default,
                    },
                    None => CursorIcon::Default,
                },
                (_, t) if t.available() => CursorIcon::Crosshair,
                _ => CursorIcon::NotAllowed,
            };
            ctx.set_cursor_icon(icon);
        }
        if !self.is_idle() && !self.is_editing_text() {
            ctx.request_repaint();
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn select_tool(
        &mut self,
        resp: &egui::Response,
        canvas: &Canvas,
        doc: &mut Document,
        mods: egui::Modifiers,
        press: Option<Pos2>,
        page: Option<Point>,
        tol: f64,
        handle_size: f32,
        out: &mut Outcome,
    ) {
        if resp.clicked() {
            if let Some(p) = page {
                let hit = edit::hit_test(doc, p, tol);
                match (hit, mods.shift) {
                    (Some(i), true) => {
                        if let Some(k) = self.selection.iter().position(|&s| s == i) {
                            self.selection.remove(k);
                        } else {
                            self.selection.push(i);
                            self.selection.sort_unstable();
                        }
                    }
                    (Some(i), false) => self.selection = vec![i],
                    (None, true) => {}
                    (None, false) => self.selection.clear(),
                }
            }
        }

        if resp.drag_started_by(PointerButton::Primary) {
            if let Some(ps) = press {
                let start = canvas.to_page(ps);
                if let Some(h) = self.handle_at(doc, canvas, ps, handle_size) {
                    let b = edit::selection_bounds(doc, &self.selection).unwrap();
                    let originals = self.selection.iter().map(|&i| (i, doc.symbols[i].transform)).collect();
                    self.mode = Mode::Resizing { handle: h, start: b, originals, recorded: false };
                } else {
                    match edit::hit_test(doc, start, tol) {
                        Some(i) => {
                            if !self.selection.contains(&i) {
                                if mods.shift {
                                    self.selection.push(i);
                                    self.selection.sort_unstable();
                                } else {
                                    self.selection = vec![i];
                                }
                            }
                            if let Some(b) = edit::selection_bounds(doc, &self.selection) {
                                let boxes = self
                                    .selection
                                    .iter()
                                    .filter_map(|&i| doc.symbols[i].bounds(Affine::IDENTITY))
                                    .collect();
                                let handle = self.move_handle(doc, start);
                                self.mode = Mode::Moving {
                                    start_bounds: b,
                                    grab: start,
                                    applied: Vec2::ZERO,
                                    recorded: false,
                                    handle,
                                    boxes,
                                };
                            }
                        }
                        None => self.mode = Mode::RubberBand { start, now: start, add: mods.shift },
                    }
                }
            }
        }

        let rulers = doc.rulers;
        let mut move_want = None;
        if let Mode::Moving { start_bounds, grab, applied, handle, boxes, .. } = &self.mode {
            let (sb, g, ap, h, boxes) = (*start_bounds, *grab, *applied, *handle, boxes.clone());
            let raw = page.map_or(ap, |p| p - g);
            move_want = Some(self.snap_move(doc, &boxes, sb, h, raw));
        }
        let mut resize_to = None;
        if let (Mode::Resizing { handle, start, .. }, Some(p)) = (&self.mode, page) {
            let (h, s) = (*handle, *start);
            resize_to = Some(self.snap_resize(doc, p, s, h));
        }
        match &mut self.mode {
            Mode::Moving { applied, recorded, .. } => {
                let want = move_want.unwrap_or(*applied);
                let step = want - *applied;
                if step.hypot() > 0.0 {
                    if !*recorded {
                        self.history.record(doc, &self.selection);
                        *recorded = true;
                    }
                    edit::move_by(doc, &self.selection, step);
                    *applied = want;
                    out.changed = true;
                }
                out.status = Some(format!(
                    "Move {} {} {}",
                    crate::canvas::fmt_units(applied.x, rulers.units),
                    crate::canvas::fmt_units(applied.y, rulers.units),
                    rulers.units.suffix()
                ));
                if resp.drag_stopped() {
                    self.mode = Mode::Idle;
                }
            }
            Mode::Resizing { handle, start, originals, recorded } => {
                if let Some(p) = resize_to {
                    let (fx, fy) = handle.frac();
                    let mut r = *start;
                    if fx == 0.0 {
                        r.x0 = p.x;
                    } else if fx == 1.0 {
                        r.x1 = p.x;
                    }
                    if fy == 0.0 {
                        r.y0 = p.y;
                    } else if fy == 1.0 {
                        r.y1 = p.y;
                    }
                    // Ctrl on a corner keeps the proportions.
                    if mods.ctrl && fx != 0.5 && fy != 0.5 && start.width() > 0.0 && start.height() > 0.0 {
                        let k = (r.width() / start.width()).abs().max((r.height() / start.height()).abs());
                        let (ax, ay) =
                            (if fx == 0.0 { start.x1 } else { start.x0 }, if fy == 0.0 { start.y1 } else { start.y0 });
                        let sx = if fx == 0.0 { -1.0 } else { 1.0 } * (r.width() / start.width()).signum() * k;
                        let sy = if fy == 0.0 { -1.0 } else { 1.0 } * (r.height() / start.height()).signum() * k;
                        let (nx, ny) = (ax + sx * start.width(), ay + sy * start.height());
                        r = if fx == 0.0 { Rect { x0: nx, x1: ax, ..r } } else { Rect { x0: ax, x1: nx, ..r } };
                        r = if fy == 0.0 { Rect { y0: ny, y1: ay, ..r } } else { Rect { y0: ay, y1: ny, ..r } };
                    }
                    let a = edit::rect_to_rect(*start, r);
                    if !*recorded && a != Affine::IDENTITY {
                        // Record the pre-drag state.
                        let mut before = doc.clone();
                        for (i, t) in originals.iter() {
                            before.symbols[*i].transform = *t;
                        }
                        self.history.record(&before, &self.selection);
                        *recorded = true;
                    }
                    for (i, t) in originals.iter() {
                        doc.symbols[*i].transform = a * *t;
                    }
                    out.changed = true;
                    out.status = Some(size_status(r.abs(), rulers.units));
                }
                if resp.drag_stopped() {
                    self.mode = Mode::Idle;
                }
            }
            Mode::RubberBand { start, now, add } => {
                if let Some(p) = page {
                    *now = p;
                }
                if resp.drag_stopped() {
                    let found = edit::select_in_rect(doc, Rect::from_points(*start, *now));
                    if *add {
                        self.selection.extend(found);
                    } else {
                        self.selection = found;
                    }
                    self.selection = edit::normalize(std::mem::take(&mut self.selection), doc.symbols.len());
                    self.mode = Mode::Idle;
                }
            }
            _ => {}
        }
    }

    fn handle_at(&self, doc: &Document, canvas: &Canvas, p: Pos2, size: f32) -> Option<Handle> {
        let b = edit::selection_bounds(doc, &self.selection)?;
        Handle::ALL.into_iter().find(|h| {
            let s = canvas.to_screen(h.point(b));
            (s - p).abs().max_elem() <= size / 2.0 + 3.0
        })
    }

    /// Selection handles and previews of what's being drawn.
    pub fn paint(&self, painter: &Painter, canvas: &Canvas, doc: &Document, tool: Tool, handle_size: f32) {
        let blue = Color32::from_rgb(0, 100, 220);
        let thin = Stroke::new(1.0, blue);
        let preview = |path: &BezPath| paint_path(painter, canvas, path, thin);

        if self.is_editing_text() {
            self.paint_text_caret(painter, canvas, doc);
        } else if let Some(b) = edit::selection_bounds(doc, &self.selection) {
            // With several symbols selected, each gets a faint outline too.
            if self.selection.len() > 1 {
                for &i in &self.selection {
                    if let Some(sb) = doc.symbols.get(i).and_then(|s| s.bounds(Affine::IDENTITY)) {
                        dashed_rect(painter, canvas, sb, Stroke::new(1.0, blue.gamma_multiply(0.5)));
                    }
                }
            }
            dashed_rect(painter, canvas, b, thin);
            if is_reshape_tool(tool) {
                self.paint_reshape(painter, canvas, doc, tool);
            } else if matches!(tool, Tool::Rotate | Tool::Slant) {
                self.paint_transform_marks(painter, canvas, doc, tool);
            } else {
                for h in Handle::ALL {
                    let c = canvas.to_screen(h.point(b));
                    let r = egui::Rect::from_center_size(c, vec2(handle_size, handle_size));
                    painter.rect_filled(r, 0.0, Color32::BLACK);
                    painter.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Outside);
                }
            }
        }

        match &self.mode {
            Mode::TextBox { start, now } => {
                dashed_rect(painter, canvas, Rect::from_points(*start, *now), thin);
            }
            Mode::RubberBand { start, now, .. } => {
                let r = egui::Rect::from_two_pos(canvas.to_screen(*start), canvas.to_screen(*now));
                painter.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(0, 100, 220, 25));
                painter.rect_stroke(r, 0.0, thin, egui::StrokeKind::Middle);
            }
            Mode::Dragging { shape, start, now, .. } => {
                let ctrl = painter.ctx().input(|i| i.modifiers.ctrl);
                if let Some(k) = edit::shape_from_drag(*shape, *start, *now, ctrl).and_then(|k| k.outline()) {
                    preview(&k);
                }
            }
            Mode::Points { points, .. } => {
                let mut pts = points.clone();
                if let Some(h) = painter.ctx().input(|i| i.pointer.hover_pos()) {
                    if canvas.rect().contains(h) {
                        pts.push(self.hover.unwrap_or(canvas.to_page(h)));
                    }
                }
                let path = if tool == Tool::Curve {
                    edit::smooth_curve(&pts, false).path
                } else {
                    let mut p = BezPath::new();
                    for (i, q) in pts.iter().enumerate() {
                        if i == 0 {
                            p.move_to(*q)
                        } else {
                            p.line_to(*q)
                        }
                    }
                    p
                };
                preview(&path);
                for q in points {
                    let c = canvas.to_screen(*q);
                    painter.rect_stroke(
                        egui::Rect::from_center_size(c, vec2(5.0, 5.0)),
                        0.0,
                        thin,
                        egui::StrokeKind::Middle,
                    );
                }
            }
            Mode::Freehand { samples } => {
                let pts: Vec<Pos2> = samples.iter().map(|p| canvas.to_screen(*p)).collect();
                painter.add(egui::Shape::line(pts, thin));
            }
            Mode::Angles { tool, center, rx, ry, start } => {
                let ell = SymbolKind::Ellipse { center: *center, rx: *rx, ry: *ry }.outline().unwrap();
                paint_path(painter, canvas, &ell, Stroke::new(1.0, blue.gamma_multiply(0.4)));
                let hover = painter.ctx().input(|i| i.pointer.hover_pos()).map(|h| canvas.to_page(h));
                if let Some(h) = hover {
                    let a = edit::ellipse_angle(*center, *rx, *ry, h);
                    match start {
                        None => {
                            let arc =
                                EllipticArc { center: *center, rx: *rx, ry: *ry, start_angle: a, sweep_angle: 0.0 };
                            let mut l = BezPath::new();
                            l.move_to(*center);
                            l.line_to(arc.start_point());
                            preview(&l);
                        }
                        Some(s) => {
                            let arc = EllipticArc {
                                center: *center,
                                rx: *rx,
                                ry: *ry,
                                start_angle: *s,
                                sweep_angle: edit::clockwise_sweep(*s, a),
                            };
                            let k = if *tool == Tool::Pie { SymbolKind::Pie(arc) } else { SymbolKind::Arc(arc) };
                            preview(&k.outline().unwrap());
                        }
                    }
                }
            }
            _ => {}
        }
        crate::assist::paint(painter, canvas, &self.assist, &self.marks, self.hit.as_ref());
    }
}

fn size_status(r: Rect, units: Units) -> String {
    format!(
        "W {}  H {} {}",
        crate::canvas::fmt_units(r.width(), units),
        crate::canvas::fmt_units(r.height(), units),
        units.suffix()
    )
}

fn dashed_rect(painter: &Painter, canvas: &Canvas, r: Rect, s: Stroke) {
    let a = canvas.to_screen(Point::new(r.x0, r.y0));
    let b = canvas.to_screen(Point::new(r.x1, r.y1));
    let rr = egui::Rect::from_two_pos(a, b);
    let c = [rr.left_top(), rr.right_top(), rr.right_bottom(), rr.left_bottom(), rr.left_top()];
    painter.extend(egui::Shape::dashed_line(&c, s, 4.0, 3.0));
}

/// Stroke a page-space path on screen.
pub fn paint_path(painter: &Painter, canvas: &Canvas, path: &BezPath, stroke: Stroke) {
    let mut line: Vec<Pos2> = Vec::new();
    let flush = |line: &mut Vec<Pos2>| {
        if line.len() >= 2 {
            painter.add(egui::Shape::line(std::mem::take(line), stroke));
        }
        line.clear();
    };
    let tol = 0.25 / canvas.view.zoom as f64;
    let mut first = None;
    kurbo::flatten(path, tol, |el| match el {
        kurbo::PathEl::MoveTo(p) => {
            flush(&mut line);
            first = Some(p);
            line.push(canvas.to_screen(p));
        }
        kurbo::PathEl::LineTo(p) => line.push(canvas.to_screen(p)),
        kurbo::PathEl::ClosePath => {
            if let Some(f) = first {
                line.push(canvas.to_screen(f));
            }
        }
        _ => {}
    });
    flush(&mut line);
}
