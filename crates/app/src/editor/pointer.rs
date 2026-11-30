//! The Pointer palette's other tools: Rotate, Slant, Reshape Points, Reshape Bezier,
//! Smooth and Unsmooth.

use super::{Editor, Mode, Outcome};
use crate::canvas::Canvas;
use crate::tools::Tool;
use eframe::egui::{self, Color32, Painter, PointerButton, Pos2, Stroke};
use rgdraw_core::edit;
use rgdraw_core::kurbo::{Affine, Point, Vec2};
use rgdraw_core::model::*;
use rgdraw_core::reshape::{self, Handle as RHandle};
use rgdraw_core::Document;

/// Screen distance (points) for picking a reshape handle.
const PICK: f32 = 6.0;

pub fn is_reshape_tool(t: Tool) -> bool {
    matches!(t, Tool::ReshapePoints | Tool::ReshapeBezier | Tool::Smooth | Tool::Unsmooth)
}

impl Editor {
    /// The single selected symbol, if exactly one is selected.
    fn single(&self) -> Option<usize> {
        match self.selection.as_slice() {
            [i] => Some(*i),
            _ => None,
        }
    }

    /// Click-to-select shared by these tools (Shift adds or removes).
    fn click_select(&mut self, doc: &Document, p: Point, tol: f64, shift: bool) {
        match (edit::hit_test(doc, p, tol), shift) {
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
        self.point_sel = None;
    }

    /// Reshape handle of the selected symbol under screen position `s`.
    pub(super) fn reshape_handle_at(
        &self,
        doc: &Document,
        canvas: &Canvas,
        s: Pos2,
        bezier: bool,
    ) -> Option<(usize, RHandle)> {
        let i = self.single()?;
        let sym = doc.symbols.get(i)?;
        let hs = reshape::handles(&sym.kind, bezier);
        // Control points win over nodes they sit on, so they can be pulled out.
        hs.iter()
            .map(|(h, p)| (*h, (canvas.to_screen(sym.transform * *p) - s).length()))
            .filter(|(_, d)| *d <= PICK)
            .min_by(|a, b| {
                let rank = |h: &RHandle| matches!(h, RHandle::Node(_)) as u8;
                (rank(&a.0), a.1).partial_cmp(&(rank(&b.0), b.1)).unwrap()
            })
            .map(|(h, _)| (i, h))
    }

    /// Rotate and Slant: drag anywhere to turn or lean the selection about its centre.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn transform_tool(
        &mut self,
        resp: &egui::Response,
        canvas: &Canvas,
        doc: &mut Document,
        tool: Tool,
        mods: egui::Modifiers,
        press: Option<Pos2>,
        page: Option<Point>,
        tol: f64,
        out: &mut Outcome,
    ) {
        if resp.clicked() {
            if let Some(p) = page {
                self.click_select(doc, p, tol, mods.shift);
            }
        }
        if resp.drag_started_by(PointerButton::Primary) {
            if let Some(ps) = press {
                let start = canvas.to_page(ps);
                if self.selection.is_empty() {
                    if let Some(i) = edit::hit_test(doc, start, tol) {
                        self.selection = vec![i];
                    }
                }
                if let Some(b) = edit::selection_bounds(doc, &self.selection) {
                    let originals = self.selection.iter().map(|&i| (i, doc.symbols[i].transform)).collect();
                    let center = b.center();
                    self.mode = if tool == Tool::Rotate {
                        Mode::Rotating { center, start, originals, recorded: false }
                    } else {
                        let half = Vec2::new((b.width() / 2.0).max(1.0), (b.height() / 2.0).max(1.0));
                        Mode::Slanting { center, start, half, axis: None, originals, recorded: false }
                    };
                } else {
                    self.mode = Mode::RubberBand { start, now: start, add: mods.shift };
                }
            }
        }

        let a = match &mut self.mode {
            Mode::Rotating { center, start, .. } => page.map(|p| {
                let a0 = (*start - *center).atan2();
                let a1 = (p - *center).atan2();
                let mut deg = (a1 - a0).to_degrees();
                deg = (deg + 180.0).rem_euclid(360.0) - 180.0;
                if mods.ctrl {
                    deg = (deg / 15.0).round() * 15.0;
                }
                out.status = Some(format!("Rotate {deg:.1}°"));
                reshape::rotation_about(*center, deg)
            }),
            Mode::Slanting { center, start, half, axis, .. } => page.map(|p| {
                let d = p - *start;
                if axis.is_none() && d.hypot() * canvas.view.zoom as f64 > 3.0 {
                    *axis = Some(d.x.abs() >= d.y.abs());
                }
                let horizontal = axis.unwrap_or(true);
                // Lean so the grabbed point follows the pointer along the slant axis.
                let (move_by, lever) = if horizontal {
                    (d.x, if (start.y - center.y).abs() > 1.0 { start.y - center.y } else { -half.y })
                } else {
                    (d.y, if (start.x - center.x).abs() > 1.0 { start.x - center.x } else { half.x })
                };
                let mut deg = (move_by / lever).atan().to_degrees().clamp(-80.0, 80.0);
                if mods.ctrl {
                    deg = (deg / 15.0).round() * 15.0;
                }
                out.status =
                    Some(format!("Slant {} {deg:.1}°", if horizontal { "horizontally" } else { "vertically" }));
                reshape::slant_about(*center, deg, horizontal)
            }),
            Mode::RubberBand { now, .. } => {
                if let Some(p) = page {
                    *now = p;
                }
                None
            }
            _ => None,
        };
        if let Some(a) = a {
            let (originals, recorded) = match &mut self.mode {
                Mode::Rotating { originals, recorded, .. } | Mode::Slanting { originals, recorded, .. } => {
                    (originals.clone(), recorded)
                }
                _ => unreachable!(),
            };
            if !*recorded && a != Affine::IDENTITY {
                let mut before = doc.clone();
                for (i, t) in &originals {
                    before.symbols[*i].transform = *t;
                }
                self.history.record(&before, &self.selection);
                if let Mode::Rotating { recorded, .. } | Mode::Slanting { recorded, .. } = &mut self.mode {
                    *recorded = true;
                }
            }
            for (i, t) in &originals {
                doc.symbols[*i].transform = a * *t;
            }
            out.changed = true;
        }
        if resp.drag_stopped() {
            if let Mode::RubberBand { start, now, add } = self.mode {
                let found = edit::select_in_rect(doc, rgdraw_core::kurbo::Rect::from_points(start, now));
                if add {
                    self.selection.extend(found);
                } else {
                    self.selection = found;
                }
                self.selection = edit::normalize(std::mem::take(&mut self.selection), doc.symbols.len());
            }
            self.mode = Mode::Idle;
        }
        if self.selection.is_empty() && self.is_idle() && out.status.is_none() && resp.hovered() {
            out.status = Some(format!(
                "{}: click a symbol, then drag to {}",
                tool.name(),
                if tool == Tool::Rotate { "rotate it" } else { "slant it" }
            ));
        }
    }

    /// Reshape Points / Reshape Bezier / Smooth / Unsmooth.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn reshape_tool(
        &mut self,
        resp: &egui::Response,
        canvas: &Canvas,
        doc: &mut Document,
        tool: Tool,
        mods: egui::Modifiers,
        pointer: Option<Pos2>,
        press: Option<Pos2>,
        page: Option<Point>,
        tol: f64,
        out: &mut Outcome,
    ) {
        let bezier = tool == Tool::ReshapeBezier;

        if resp.secondary_clicked() {
            if let Some(s) = pointer {
                self.point_sel = self.reshape_handle_at(doc, canvas, s, bezier);
            }
        }
        self.point_menu(resp, doc, out);

        if resp.clicked() {
            if let (Some(s), Some(p)) = (pointer, page) {
                let on_handle = self.reshape_handle_at(doc, canvas, s, bezier);
                match tool {
                    Tool::Smooth | Tool::Unsmooth => {
                        let smooth = tool == Tool::Smooth;
                        let target = match on_handle {
                            Some((i, RHandle::Node(id))) => Some((i, Some(id))),
                            _ => self
                                .single()
                                .filter(|&i| edit::symbol_hit(&doc.symbols[i], Affine::IDENTITY, p, tol))
                                .map(|i| (i, None)),
                        };
                        match target {
                            Some((i, id)) if reshape::node_path(&doc.symbols[i].kind).is_some() => {
                                self.history.record(doc, &self.selection);
                                reshape::set_smooth(&mut doc.symbols[i], id, smooth);
                                out.changed = true;
                                out.status = Some(format!(
                                    "{} {}",
                                    if smooth { "Smoothed" } else { "Unsmoothed" },
                                    if id.is_some() { "the point" } else { "every point" }
                                ));
                            }
                            Some(_) => {
                                out.status =
                                    Some("Only lines, polylines, curves and freehand shapes have points".into())
                            }
                            None => self.click_select(doc, p, tol, mods.shift),
                        }
                    }
                    _ => {
                        if let Some(h) = on_handle {
                            self.point_sel = Some(h);
                        } else if let Some(i) = self.single() {
                            let sym = &doc.symbols[i];
                            let local = sym.transform.inverse() * p;
                            let ltol = tol / sym.transform.determinant().abs().sqrt().max(1e-9);
                            let mut copy = sym.clone();
                            if let Some(h) = reshape::insert_point(&mut copy, local, ltol) {
                                self.history.record(doc, &self.selection);
                                doc.symbols[i] = copy;
                                self.point_sel = Some((i, h));
                                out.changed = true;
                                out.status = Some("Point added".into());
                            } else {
                                self.click_select(doc, p, tol, mods.shift);
                            }
                        } else {
                            self.click_select(doc, p, tol, mods.shift);
                        }
                    }
                }
            }
        }

        if resp.drag_started_by(PointerButton::Primary) && !matches!(tool, Tool::Smooth | Tool::Unsmooth) {
            if let Some(ps) = press {
                if let Some((sym, handle)) = self.reshape_handle_at(doc, canvas, ps, bezier) {
                    self.point_sel = Some((sym, handle));
                    self.mode = Mode::Reshaping { sym, handle, recorded: false };
                }
            }
        }
        let reshape_to = match (&self.mode, page) {
            (Mode::Reshaping { sym, .. }, Some(p)) => {
                let s = *sym;
                Some(self.snap_draw(doc, p, None, &[s]))
            }
            _ => None,
        };
        if let Mode::Reshaping { sym, handle, recorded } = &mut self.mode {
            if let Some(p) = reshape_to {
                let s = &doc.symbols[*sym];
                let local = s.transform.inverse() * p;
                let mut copy = s.clone();
                reshape::drag_handle(&mut copy, *handle, local, mods.ctrl);
                if copy != doc.symbols[*sym] {
                    if !*recorded {
                        self.history.record(doc, &self.selection);
                        *recorded = true;
                    }
                    doc.symbols[*sym] = copy;
                    out.changed = true;
                }
            }
            if resp.drag_stopped() {
                self.mode = Mode::Idle;
            }
        }

        if out.status.is_none() && resp.hovered() && self.is_idle() {
            out.status = Some(
                match (tool, self.single()) {
                    (_, None) => "Click a symbol to show its points",
                    (Tool::ReshapePoints, _) => {
                        "Drag a point to move it; click the outline to add one; right-click a point for more (Del deletes the selected point)"
                    }
                    (Tool::ReshapeBezier, _) => {
                        "Drag points and control handles; Ctrl+drag a handle for a sharp corner; right-click a point for more"
                    }
                    (Tool::Smooth, _) => "Click a point to round it, or the outline to round every point",
                    _ => "Click a point to make it a sharp corner, or the outline for every point",
                }
                .into(),
            );
        }
    }

    /// Right-click menu on a point.
    fn point_menu(&mut self, resp: &egui::Response, doc: &mut Document, out: &mut Outcome) {
        let Some((i, RHandle::Node(id))) = self.point_sel else { return };
        if i >= doc.symbols.len() {
            return;
        }
        resp.context_menu(|ui| {
            let mut act: Option<&str> = None;
            if ui.button("Delete point").clicked() {
                act = Some("delete");
            }
            if ui.button("Duplicate point").clicked() {
                act = Some("duplicate");
            }
            if ui.button("Cut symbol here").clicked() {
                act = Some("cut");
            }
            ui.separator();
            if ui.button("Smooth").clicked() {
                act = Some("smooth");
            }
            if ui.button("Unsmooth (sharp corner)").clicked() {
                act = Some("unsmooth");
            }
            if let Some(a) = act {
                ui.close();
                self.point_action(doc, i, id, a, out);
            }
        });
    }

    fn point_action(&mut self, doc: &mut Document, i: usize, id: reshape::NodeId, action: &str, out: &mut Outcome) {
        let before = doc.clone();
        let sel_before = self.selection.clone();
        let ok = match action {
            "delete" => reshape::delete_point(&mut doc.symbols[i], id),
            "duplicate" => reshape::duplicate_point(&mut doc.symbols[i], id),
            "smooth" | "unsmooth" => reshape::set_smooth(&mut doc.symbols[i], Some(id), action == "smooth"),
            "cut" => match reshape::cut_at(&doc.symbols[i], id) {
                Some(parts) => {
                    let n = parts.len();
                    doc.symbols.splice(i..=i, parts);
                    self.selection = vec![i];
                    out.status = Some(if n == 2 { "Cut in two".into() } else { "Opened at the point".into() });
                    true
                }
                None => {
                    out.status = Some("Can't cut at the end of an open symbol".into());
                    false
                }
            },
            _ => false,
        };
        if ok {
            self.history.record(&before, &sel_before);
            self.point_sel = None;
            out.changed = true;
        } else if action == "delete" {
            out.status = Some("A symbol needs at least two points".into());
        }
    }

    pub fn has_point_selected(&self) -> bool {
        matches!(self.point_sel, Some((_, RHandle::Node(_))))
    }

    /// Del / Ins while a point is selected in a reshape tool.
    pub fn point_key(&mut self, doc: &mut Document, tool: Tool, delete: bool) -> Option<Outcome> {
        if !is_reshape_tool(tool) {
            return None;
        }
        let (i, RHandle::Node(id)) = self.point_sel? else { return None };
        if i >= doc.symbols.len() {
            return None;
        }
        let mut out = Outcome::default();
        self.point_action(doc, i, id, if delete { "delete" } else { "duplicate" }, &mut out);
        Some(out)
    }

    /// Points and control handles of the selected symbol.
    pub(super) fn paint_reshape(&self, painter: &Painter, canvas: &Canvas, doc: &Document, tool: Tool) {
        let Some(i) = self.single() else { return };
        let Some(sym) = doc.symbols.get(i) else { return };
        let bezier = tool == Tool::ReshapeBezier;
        let blue = Color32::from_rgb(0, 100, 220);
        let t = sym.transform;
        let hs = reshape::handles(&sym.kind, bezier);
        if hs.is_empty() {
            return;
        }
        // Control arms first, then handles on top.
        if bezier {
            if let Some(np) = reshape::node_path(&sym.kind) {
                for id in np.node_ids() {
                    let n = np.node(id).unwrap();
                    for c in [n.c_in, n.c_out].into_iter().flatten() {
                        painter
                            .line_segment([canvas.to_screen(t * n.p), canvas.to_screen(t * c)], Stroke::new(1.0, blue));
                    }
                }
            }
        }
        for (h, p) in hs {
            let s = canvas.to_screen(t * p);
            let selected = self.point_sel == Some((i, h));
            match h {
                RHandle::ControlIn(_) | RHandle::ControlOut(_) => {
                    painter.circle_filled(s, 3.5, if selected { Color32::RED } else { blue });
                }
                RHandle::Node(id) => {
                    let smooth = reshape::node_path(&sym.kind)
                        .and_then(|np| np.node(id).map(|n| n.kind == NodeKind::Smooth))
                        .unwrap_or(false);
                    let r = egui::Rect::from_center_size(s, egui::vec2(7.0, 7.0));
                    let fill = if selected { Color32::RED } else { Color32::WHITE };
                    if smooth {
                        painter.circle(s, 4.0, fill, Stroke::new(1.5, Color32::BLACK));
                    } else {
                        painter.rect(r, 0.0, fill, Stroke::new(1.5, Color32::BLACK), egui::StrokeKind::Middle);
                    }
                }
                _ => {
                    // Corner and angle handles: diamonds.
                    let d = 5.0;
                    let pts = vec![
                        s + egui::vec2(0.0, -d),
                        s + egui::vec2(d, 0.0),
                        s + egui::vec2(0.0, d),
                        s + egui::vec2(-d, 0.0),
                    ];
                    painter.add(egui::Shape::convex_polygon(
                        pts,
                        if selected { Color32::RED } else { Color32::WHITE },
                        Stroke::new(1.5, Color32::BLACK),
                    ));
                }
            }
        }
    }

    /// Selection markers for Rotate (round corners and a centre cross) and Slant.
    pub(super) fn paint_transform_marks(&self, painter: &Painter, canvas: &Canvas, doc: &Document, tool: Tool) {
        let Some(b) = edit::selection_bounds(doc, &self.selection) else { return };
        let blue = Color32::from_rgb(0, 100, 220);
        let c = canvas.to_screen(b.center());
        painter.line_segment([c - egui::vec2(6.0, 0.0), c + egui::vec2(6.0, 0.0)], Stroke::new(1.0, blue));
        painter.line_segment([c - egui::vec2(0.0, 6.0), c + egui::vec2(0.0, 6.0)], Stroke::new(1.0, blue));
        let corners = [Point::new(b.x0, b.y0), Point::new(b.x1, b.y0), Point::new(b.x1, b.y1), Point::new(b.x0, b.y1)];
        let mids = [
            Point::new(b.center().x, b.y0),
            Point::new(b.x1, b.center().y),
            Point::new(b.center().x, b.y1),
            Point::new(b.x0, b.center().y),
        ];
        if tool == Tool::Rotate {
            for p in corners {
                painter.circle(canvas.to_screen(p), 4.0, Color32::WHITE, Stroke::new(1.5, Color32::BLACK));
            }
        } else {
            for p in mids {
                let s = canvas.to_screen(p);
                let d = 5.0;
                let pts = vec![
                    s + egui::vec2(0.0, -d),
                    s + egui::vec2(d, 0.0),
                    s + egui::vec2(0.0, d),
                    s + egui::vec2(-d, 0.0),
                ];
                painter.add(egui::Shape::convex_polygon(pts, Color32::WHITE, Stroke::new(1.5, Color32::BLACK)));
            }
        }
    }
}
