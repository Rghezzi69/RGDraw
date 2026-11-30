//! The drawing area: page, rulers, grid, the rendered drawing, and view navigation.

use crate::tools::Tool;
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, FontId, PointerButton, Pos2, Rect, Sense, Shape, Stroke, TextureHandle,
    TextureOptions, Vec2,
};
use rgdraw_core::kurbo;
use rgdraw_core::model::Units;
use rgdraw_core::Document;
use rgdraw_render::{render, RenderOptions};
use std::path::Path;
use std::time::Instant;

pub const RULER: f32 = 22.0;
const MIN_ZOOM: f32 = 0.05;
const MAX_ZOOM: f32 = 64.0;

/// Screen points per page px, and the page position shown at the canvas's top-left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub zoom: f32,
    pub origin: Vec2,
}

impl Default for View {
    fn default() -> Self {
        View { zoom: 1.0, origin: Vec2::ZERO }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct CacheKey {
    revision: u64,
    view: (u32, u32, u32),
    size: [usize; 2],
    ppp: u32,
}

pub struct Canvas {
    pub view: View,
    history: Vec<View>,
    /// Fit the page into the window on the next frame (after open/new).
    pub fit_pending: bool,
    /// Frames left to re-apply the fit while the panel layout settles.
    fit_frames: u8,
    texture: Option<TextureHandle>,
    key: Option<CacheKey>,
    zoom_drag: Option<Pos2>,
    /// Pointer position in page px, if over the canvas.
    pub pointer: Option<kurbo::Point>,
    pub render_ms: f32,
    rect: Rect,
}

impl Default for Canvas {
    fn default() -> Self {
        Canvas {
            view: View::default(),
            history: Vec::new(),
            fit_pending: true,
            fit_frames: 0,
            texture: None,
            key: None,
            zoom_drag: None,
            pointer: None,
            render_ms: 0.0,
            rect: Rect::NOTHING,
        }
    }
}

/// What the canvas leaves for the editor to handle this frame.
pub struct CanvasFrame {
    /// Canvas interaction, for tools other than Zoom. `None` while panning or when
    /// the canvas is too small to show.
    pub response: Option<egui::Response>,
}

impl Canvas {
    pub fn to_screen(&self, p: kurbo::Point) -> Pos2 {
        self.rect.min + (vec2(p.x as f32, p.y as f32) - self.view.origin) * self.view.zoom
    }

    pub fn to_page(&self, s: Pos2) -> kurbo::Point {
        let v = (s - self.rect.min) / self.view.zoom + self.view.origin;
        kurbo::Point::new(v.x as f64, v.y as f64)
    }

    fn push_history(&mut self) {
        if self.history.last() != Some(&self.view) {
            self.history.push(self.view);
            if self.history.len() > 50 {
                self.history.remove(0);
            }
        }
    }

    pub fn has_previous(&self) -> bool {
        !self.history.is_empty()
    }

    /// View > Previous View.
    pub fn previous(&mut self) {
        if let Some(v) = self.history.pop() {
            self.view = v;
        }
    }

    /// Zoom by `factor` keeping the page point under `at` fixed.
    pub fn zoom_at(&mut self, at: Pos2, factor: f32) {
        let before = self.to_page(at);
        self.view.zoom = (self.view.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let after = self.to_page(at);
        self.view.origin -= vec2((after.x - before.x) as f32, (after.y - before.y) as f32);
    }

    pub fn zoom_centered(&mut self, factor: f32) {
        self.push_history();
        self.zoom_at(self.rect.center(), factor);
    }

    /// Fit a page-space rectangle into the canvas.
    fn show_rect(&mut self, r: kurbo::Rect, padding: f32) {
        let avail = self.rect.size() - Vec2::splat(2.0 * padding);
        if avail.x <= 1.0 || avail.y <= 1.0 || r.width() <= 0.0 || r.height() <= 0.0 {
            return;
        }
        let z = (avail.x / r.width() as f32).min(avail.y / r.height() as f32).clamp(MIN_ZOOM, MAX_ZOOM);
        self.view.zoom = z;
        let c = r.center();
        self.view.origin = vec2(c.x as f32, c.y as f32) - self.rect.size() / (2.0 * z);
    }

    /// View Page: the whole page in the window.
    pub fn view_page(&mut self, doc: &Document) {
        self.push_history();
        self.show_rect(doc.page.rect(), 24.0);
    }

    /// Actual Size: one page px per screen point, i.e. 1 inch on paper is about 1 inch
    /// on a monitor at 100% scaling. Keeps the centre of the window in place.
    pub fn actual_size(&mut self) {
        self.push_history();
        let c = self.rect.center();
        self.zoom_at(c, 1.0 / self.view.zoom);
    }

    pub fn rect(&self) -> Rect {
        self.rect
    }

    /// Pan when the pointer is held near the canvas edge (Preferences > Auto Scroll).
    pub fn auto_scroll(&mut self, ctx: &egui::Context, pointer: Pos2) {
        const EDGE: f32 = 24.0;
        let r = self.rect;
        let push = |p: f32, lo: f32, hi: f32| -> f32 {
            if p < lo + EDGE {
                -((lo + EDGE - p) / EDGE).min(3.0)
            } else if p > hi - EDGE {
                ((p - (hi - EDGE)) / EDGE).min(3.0)
            } else {
                0.0
            }
        };
        let v = vec2(push(pointer.x, r.min.x, r.max.x), push(pointer.y, r.min.y, r.max.y));
        if v != Vec2::ZERO {
            self.view.origin += v * 12.0 / self.view.zoom;
            ctx.request_repaint();
        }
    }

    /// Drop the cached image so the next frame re-renders (Redraw).
    pub fn invalidate(&mut self) {
        self.key = None;
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        doc: &Document,
        revision: u64,
        tool: Tool,
        base_dir: Option<&Path>,
    ) -> CanvasFrame {
        let mut frame = CanvasFrame { response: None };
        let full = ui.available_rect_before_wrap();
        let ruler = if doc.rulers.visible { RULER } else { 0.0 };
        self.rect = Rect::from_min_max(full.min + vec2(ruler, ruler), full.max);
        if self.rect.width() < 2.0 || self.rect.height() < 2.0 {
            return frame;
        }
        if self.fit_pending {
            self.fit_pending = false;
            self.fit_frames = 3;
            self.history.clear();
        }
        if self.fit_frames > 0 {
            // egui sizes panels over the first frames, so keep fitting until stable.
            self.fit_frames -= 1;
            self.show_rect(doc.page.rect(), 24.0);
            ui.ctx().request_repaint();
        }

        let resp = ui.interact(self.rect, ui.scope_id().with("canvas"), Sense::click_and_drag());
        let panning = self.handle_input(ui, &resp, tool);
        self.pointer = resp.hover_pos().map(|p| self.to_page(p));

        let painter = ui.painter_at(self.rect);
        let dark = ui.visuals().dark_mode;
        painter.rect_filled(self.rect, 0.0, if dark { Color32::from_gray(48) } else { Color32::from_gray(160) });

        // Page with a drop shadow.
        let page = Rect::from_min_max(
            self.to_screen(kurbo::Point::ZERO),
            self.to_screen(kurbo::Point::new(doc.page.width, doc.page.height)),
        );
        painter.rect_filled(page.translate(vec2(4.0, 4.0)), 0.0, Color32::from_black_alpha(90));
        painter.rect_filled(page, 0.0, Color32::WHITE);
        self.paint_grid(&painter, doc, page);
        let m = doc.page.margins;
        let margin = Rect::from_min_max(
            self.to_screen(kurbo::Point::new(m.left, m.top)),
            self.to_screen(kurbo::Point::new(doc.page.width - m.right, doc.page.height - m.bottom)),
        );
        if margin.is_positive() {
            let s = Stroke::new(1.0, Color32::from_rgb(150, 180, 230));
            let c =
                [margin.left_top(), margin.right_top(), margin.right_bottom(), margin.left_bottom(), margin.left_top()];
            for w in c.windows(2) {
                painter.extend(Shape::dashed_line(&[w[0], w[1]], s, 4.0, 4.0));
            }
        }

        self.paint_drawing(ui, &painter, doc, revision, base_dir);

        if let (Some(start), Some(now)) = (self.zoom_drag, resp.interact_pointer_pos()) {
            let r = Rect::from_two_pos(start, now);
            painter.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::from_rgb(0, 90, 200)), egui::StrokeKind::Middle);
            painter.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(0, 90, 200, 30));
        }

        if doc.rulers.visible {
            self.paint_rulers(ui, full, doc);
        }
        if resp.hovered() {
            if panning {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            } else if tool == Tool::Zoom {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ZoomIn);
            }
        }
        if tool != Tool::Zoom && !panning {
            frame.response = Some(resp);
        }
        frame
    }

    /// Wheel, pinch, panning and the Zoom tool. Returns true while panning.
    fn handle_input(&mut self, ui: &egui::Ui, resp: &egui::Response, tool: Tool) -> bool {
        let (scroll, zoom, mods, space) =
            ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.modifiers, i.key_down(egui::Key::Space)));
        if resp.hovered() {
            if zoom != 1.0 {
                if let Some(p) = resp.hover_pos() {
                    self.zoom_at(p, zoom);
                }
            } else if scroll != Vec2::ZERO {
                self.view.origin -= scroll / self.view.zoom;
            }
        }
        // Pan: middle drag anywhere, or Space + drag.
        if resp.dragged_by(PointerButton::Middle) || (space && resp.dragged_by(PointerButton::Primary)) {
            self.view.origin -= resp.drag_delta() / self.view.zoom;
            return true;
        }
        if tool == Tool::Zoom {
            if resp.drag_started_by(PointerButton::Primary) {
                self.zoom_drag = resp.interact_pointer_pos();
            }
            if resp.drag_stopped() {
                if let (Some(a), Some(b)) = (self.zoom_drag.take(), resp.interact_pointer_pos()) {
                    let r = Rect::from_two_pos(a, b);
                    if r.width() > 4.0 && r.height() > 4.0 {
                        self.push_history();
                        let (p0, p1) = (self.to_page(r.min), self.to_page(r.max));
                        self.show_rect(kurbo::Rect::from_points(p0, p1), 0.0);
                    }
                }
            }
            if resp.clicked() {
                if let Some(p) = resp.interact_pointer_pos() {
                    self.push_history();
                    self.zoom_at(p, if mods.shift { 0.5 } else { 2.0 });
                }
            }
        }
        false
    }

    fn paint_drawing(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        doc: &Document,
        revision: u64,
        base_dir: Option<&Path>,
    ) {
        let ppp = ui.ctx().pixels_per_point();
        let size = [(self.rect.width() * ppp).round() as usize, (self.rect.height() * ppp).round() as usize];
        let key = CacheKey {
            revision,
            view: (self.view.zoom.to_bits(), self.view.origin.x.to_bits(), self.view.origin.y.to_bits()),
            size,
            ppp: ppp.to_bits(),
        };
        if self.key != Some(key) || self.texture.is_none() {
            let t0 = Instant::now();
            let Some(mut pm) = rgdraw_render::tiny_skia::Pixmap::new(size[0] as u32, size[1] as u32) else { return };
            let z = (self.view.zoom * ppp) as f64;
            let view = kurbo::Affine::scale(z)
                * kurbo::Affine::translate((-self.view.origin.x as f64, -self.view.origin.y as f64));
            let opts = RenderOptions { base_dir: base_dir.map(Path::to_path_buf) };
            render(doc, &mut pm.as_mut(), view, &opts);
            let img = egui::ColorImage::from_rgba_premultiplied(size, pm.data());
            match &mut self.texture {
                Some(t) => t.set(img, TextureOptions::NEAREST),
                None => self.texture = Some(ui.ctx().load_texture("drawing", img, TextureOptions::NEAREST)),
            }
            self.key = Some(key);
            self.render_ms = t0.elapsed().as_secs_f32() * 1000.0;
        }
        if let Some(t) = &self.texture {
            painter.image(t.id(), self.rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
    }

    fn paint_grid(&self, painter: &egui::Painter, doc: &Document, page: Rect) {
        if !doc.rulers.grid {
            return;
        }
        let mut step = doc.rulers.grid_spacing.max(0.1) as f32;
        while step * self.view.zoom < 8.0 {
            step *= 2.0;
        }
        let col = Color32::from_rgb(215, 225, 240);
        let clip = page.intersect(self.rect);
        let mut x = (self.view.origin.x.max(0.0) / step).floor() * step;
        while x <= doc.page.width as f32 {
            let sx = self.rect.min.x + (x - self.view.origin.x) * self.view.zoom;
            if sx > clip.max.x {
                break;
            }
            if sx >= clip.min.x {
                painter.vline(sx, clip.y_range(), Stroke::new(1.0, col));
            }
            x += step;
        }
        let mut y = (self.view.origin.y.max(0.0) / step).floor() * step;
        while y <= doc.page.height as f32 {
            let sy = self.rect.min.y + (y - self.view.origin.y) * self.view.zoom;
            if sy > clip.max.y {
                break;
            }
            if sy >= clip.min.y {
                painter.hline(clip.x_range(), sy, Stroke::new(1.0, col));
            }
            y += step;
        }
    }

    fn paint_rulers(&self, ui: &egui::Ui, full: Rect, doc: &Document) {
        let painter = ui.painter_at(full);
        let v = ui.visuals();
        let bg = v.extreme_bg_color;
        let fg = v.text_color();
        let weak = v.weak_text_color();
        let top = Rect::from_min_max(pos2(self.rect.min.x, full.min.y), pos2(full.max.x, self.rect.min.y));
        let left = Rect::from_min_max(pos2(full.min.x, self.rect.min.y), pos2(self.rect.min.x, full.max.y));
        let corner = Rect::from_min_max(full.min, self.rect.min);
        for r in [top, left, corner] {
            painter.rect_filled(r, 0.0, bg);
        }
        painter.hline(full.x_range(), self.rect.min.y - 0.5, Stroke::new(1.0, weak));
        painter.vline(self.rect.min.x - 0.5, full.y_range(), Stroke::new(1.0, weak));
        painter.text(
            corner.center(),
            Align2::CENTER_CENTER,
            doc.rulers.units.suffix(),
            FontId::proportional(10.0),
            weak,
        );

        let unit = doc.rulers.units.px_per_unit() as f32;
        let div = doc.rulers.divisions.max(1);
        let unit_pts = unit * self.view.zoom;
        // Label every n units so labels stay at least ~40 points apart.
        let mut label_every = 1u32;
        for n in [1u32, 2, 5, 10, 20, 50, 100] {
            label_every = n;
            if unit_pts * n as f32 >= 40.0 {
                break;
            }
        }
        let ticks_per_unit = if unit_pts / div as f32 >= 4.0 {
            div
        } else if unit_pts / 2.0 >= 4.0 {
            2
        } else {
            1
        };
        let font = FontId::proportional(9.5);
        let stroke = Stroke::new(1.0, fg.gamma_multiply(0.7));

        let axis = |horizontal: bool| {
            let (start_px, len, o) = if horizontal {
                (self.view.origin.x, self.rect.width(), self.rect.min.x)
            } else {
                (self.view.origin.y, self.rect.height(), self.rect.min.y)
            };
            let end_px = start_px + len / self.view.zoom;
            let first = (start_px / unit).floor() as i64;
            let last = (end_px / unit).ceil() as i64;
            for k in first..=last {
                for t in 0..ticks_per_unit {
                    let px = (k as f32 + t as f32 / ticks_per_unit as f32) * unit;
                    let s = o + (px - start_px) * self.view.zoom;
                    if s < o || s > o + len {
                        continue;
                    }
                    let major = t == 0 && k.rem_euclid(label_every as i64) == 0;
                    let frac = if t == 0 {
                        if major {
                            1.0
                        } else {
                            0.55
                        }
                    } else if ticks_per_unit % 2 == 0 && t == ticks_per_unit / 2 {
                        0.45
                    } else {
                        0.25
                    };
                    let l = RULER * frac;
                    if horizontal {
                        painter.vline(s, (top.max.y - l)..=top.max.y, stroke);
                        if major {
                            painter.text(
                                pos2(s + 2.0, top.min.y + 1.0),
                                Align2::LEFT_TOP,
                                k.to_string(),
                                font.clone(),
                                fg,
                            );
                        }
                    } else {
                        painter.hline((left.max.x - l)..=left.max.x, s, stroke);
                        if major {
                            painter.text(
                                pos2(left.min.x + 2.0, s + 1.0),
                                Align2::LEFT_TOP,
                                k.to_string(),
                                font.clone(),
                                fg,
                            );
                        }
                    }
                }
            }
        };
        axis(true);
        axis(false);

        if let Some(p) = self.pointer {
            let s = self.to_screen(p);
            let mark = Stroke::new(1.0, Color32::from_rgb(220, 40, 40));
            painter.vline(s.x, top.y_range(), mark);
            painter.hline(left.x_range(), s.y, mark);
        }
    }
}

/// Format a page coordinate in ruler units for the status bar.
pub fn fmt_units(px: f64, units: Units) -> String {
    let v = px / units.px_per_unit();
    match units {
        Units::Inches => format!("{v:.2}"),
        Units::Centimetres => format!("{v:.1}"),
    }
}
