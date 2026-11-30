//! Tool palettes and their icons. Icons are drawn with vector shapes at run time;
//! no Micrografx artwork is used.

use eframe::egui::{self, pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    // Pointer palette
    Select,
    Rotate,
    Slant,
    ReshapePoints,
    ReshapeBezier,
    Smooth,
    Unsmooth,
    // Draw palette
    Line,
    Rectangle,
    RoundRect,
    Ellipse,
    Curve,
    Polyline,
    Pie,
    Arc,
    Freehand,
    // Text palette
    Text,
    // View palette
    Zoom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewAction {
    ActualSize,
    ViewPage,
    Previous,
    Redraw,
}

pub const POINTER_TOOLS: &[Tool] =
    &[Tool::Select, Tool::Rotate, Tool::Slant, Tool::ReshapePoints, Tool::ReshapeBezier, Tool::Smooth, Tool::Unsmooth];
pub const DRAW_TOOLS: &[Tool] = &[
    Tool::Line,
    Tool::Rectangle,
    Tool::RoundRect,
    Tool::Ellipse,
    Tool::Curve,
    Tool::Polyline,
    Tool::Pie,
    Tool::Arc,
    Tool::Freehand,
];
pub const VIEW_ACTIONS: &[ViewAction] =
    &[ViewAction::ActualSize, ViewAction::ViewPage, ViewAction::Previous, ViewAction::Redraw];

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Tool::Select => "Select (Shift adds, drag a box, drag handles to resize)",
            Tool::Rotate => "Rotate (drag; Ctrl for 15° steps)",
            Tool::Slant => "Slant (drag sideways or up and down; Ctrl for 15° steps)",
            Tool::ReshapePoints => "Reshape points (drag points, click the outline to add, right-click for more)",
            Tool::ReshapeBezier => "Reshape Bezier (drag control handles; Ctrl for a sharp corner)",
            Tool::Smooth => "Smooth (click a point, or the outline for all)",
            Tool::Unsmooth => "Unsmooth (click a point, or the outline for all)",
            Tool::Line => "Line (Ctrl for 45° steps)",
            Tool::Rectangle => "Rectangle (Ctrl for a square)",
            Tool::RoundRect => "Rounded rectangle (Ctrl for a square)",
            Tool::Ellipse => "Ellipse (Ctrl for a circle)",
            Tool::Curve => "Curve (click points, double-click or Enter to finish)",
            Tool::Polyline => "Polyline (click points, double-click or Enter to finish; Ctrl for 45° steps)",
            Tool::Pie => "Pie (drag the ellipse, then click start and end)",
            Tool::Arc => "Arc (drag the ellipse, then click start and end)",
            Tool::Freehand => "Freehand (drag)",
            Tool::Text => "Text (click to type, or click text to edit it)",
            Tool::Zoom => "Zoom (click: in, Shift+click: out, drag: area)",
        }
    }

    /// Whether the tool does anything yet.
    pub fn available(self) -> bool {
        self.phase_note().is_none()
    }

    /// A note for tools that aren't implemented yet (none at the moment).
    pub fn phase_note(self) -> Option<&'static str> {
        None
    }
}

impl ViewAction {
    pub fn name(self) -> &'static str {
        match self {
            ViewAction::ActualSize => "Actual size",
            ViewAction::ViewPage => "View page",
            ViewAction::Previous => "Previous view",
            ViewAction::Redraw => "Redraw (F3)",
        }
    }
}

/// A square tool button with a painted icon.
pub fn icon_button(
    ui: &mut egui::Ui,
    selected: bool,
    enabled: bool,
    paint: impl FnOnce(&Painter, Rect, Color32),
) -> egui::Response {
    let size = vec2(30.0, 30.0);
    let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    if ui.is_rect_visible(rect) {
        let v = ui.visuals();
        let wv = if selected { &v.widgets.active } else { v.widgets.style(&resp) };
        let fill = if selected {
            v.selection.bg_fill
        } else if resp.hovered() {
            wv.weak_bg_fill
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect(
            rect,
            4.0,
            fill,
            if selected || resp.hovered() { wv.bg_stroke } else { Stroke::NONE },
            egui::StrokeKind::Inside,
        );
        let fg = if !enabled {
            v.weak_text_color().gamma_multiply(0.7)
        } else if selected {
            v.selection.stroke.color
        } else {
            v.text_color()
        };
        paint(ui.painter(), rect.shrink(7.0), fg);
    }
    resp
}

/// Map unit coordinates (0..1) into the icon rect.
fn u(r: Rect, x: f32, y: f32) -> Pos2 {
    pos2(r.left() + x * r.width(), r.top() + y * r.height())
}

#[allow(clippy::too_many_arguments)]
fn ellipse_points(r: Rect, cx: f32, cy: f32, rx: f32, ry: f32, a0: f32, a1: f32, n: usize) -> Vec<Pos2> {
    (0..=n)
        .map(|i| {
            let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
            u(r, cx + rx * a.cos(), cy + ry * a.sin())
        })
        .collect()
}

pub fn paint_tool(p: &Painter, r: Rect, c: Color32, tool: Tool) {
    let s = Stroke::new(1.5, c);
    let line = |a: Pos2, b: Pos2| {
        p.line_segment([a, b], s);
    };
    match tool {
        Tool::Select => {
            let pts = vec![
                u(r, 0.2, 0.0),
                u(r, 0.2, 0.85),
                u(r, 0.42, 0.65),
                u(r, 0.58, 1.0),
                u(r, 0.72, 0.93),
                u(r, 0.56, 0.6),
                u(r, 0.85, 0.6),
            ];
            p.add(Shape::closed_line(pts, s));
        }
        Tool::Rotate => {
            p.add(Shape::line(ellipse_points(r, 0.5, 0.5, 0.42, 0.42, 200.0, 470.0, 24), s));
            let tip = u(r, 0.5 + 0.42 * 110f32.to_radians().cos(), 0.5 + 0.42 * 110f32.to_radians().sin());
            p.add(Shape::convex_polygon(
                vec![tip + vec2(-4.0, -3.0), tip + vec2(3.0, -4.0), tip + vec2(1.0, 3.0)],
                c,
                Stroke::NONE,
            ));
        }
        Tool::Slant => {
            p.add(Shape::closed_line(vec![u(r, 0.3, 0.1), u(r, 1.0, 0.1), u(r, 0.7, 0.9), u(r, 0.0, 0.9)], s));
        }
        Tool::ReshapePoints | Tool::ReshapeBezier | Tool::Smooth | Tool::Unsmooth => {
            let a = u(r, 0.0, 0.9);
            let b = u(r, 1.0, 0.9);
            let (c1, c2) = match tool {
                Tool::Unsmooth => (u(r, 0.5, 0.05), u(r, 0.5, 0.05)),
                _ => (u(r, 0.1, 0.0), u(r, 0.9, 0.0)),
            };
            if tool == Tool::Unsmooth {
                p.add(Shape::line(vec![a, c1, b], s));
            } else {
                p.add(Shape::CubicBezier(egui::epaint::CubicBezierShape::from_points_stroke(
                    [a, c1, c2, b],
                    false,
                    Color32::TRANSPARENT,
                    s,
                )));
            }
            let mid = u(r, 0.5, 0.33);
            match tool {
                Tool::ReshapePoints => {
                    for q in [a, b] {
                        p.rect_filled(Rect::from_center_size(q, vec2(5.0, 5.0)), 0.0, c);
                    }
                }
                Tool::ReshapeBezier => {
                    p.line_segment([a, c1], Stroke::new(1.0, c));
                    p.line_segment([b, c2], Stroke::new(1.0, c));
                    p.circle_filled(c1, 2.5, c);
                    p.circle_filled(c2, 2.5, c);
                }
                Tool::Smooth => {
                    p.circle_stroke(mid, 3.0, s);
                }
                _ => {
                    p.rect_filled(Rect::from_center_size(c1, vec2(5.0, 5.0)), 0.0, c);
                }
            }
        }
        Tool::Line => line(u(r, 0.0, 1.0), u(r, 1.0, 0.0)),
        Tool::Rectangle => {
            p.rect_stroke(Rect::from_min_max(u(r, 0.0, 0.15), u(r, 1.0, 0.85)), 0.0, s, egui::StrokeKind::Middle);
        }
        Tool::RoundRect => {
            p.rect_stroke(Rect::from_min_max(u(r, 0.0, 0.15), u(r, 1.0, 0.85)), 5.0, s, egui::StrokeKind::Middle);
        }
        Tool::Ellipse => {
            p.add(Shape::closed_line(ellipse_points(r, 0.5, 0.5, 0.5, 0.36, 0.0, 360.0, 32), s));
        }
        Tool::Curve => {
            p.add(Shape::CubicBezier(egui::epaint::CubicBezierShape::from_points_stroke(
                [u(r, 0.0, 0.8), u(r, 0.3, -0.3), u(r, 0.6, 1.3), u(r, 1.0, 0.2)],
                false,
                Color32::TRANSPARENT,
                s,
            )));
        }
        Tool::Polyline => {
            p.add(Shape::line(vec![u(r, 0.0, 0.9), u(r, 0.3, 0.1), u(r, 0.6, 0.7), u(r, 1.0, 0.0)], s));
        }
        Tool::Pie => {
            let mut pts = vec![u(r, 0.5, 0.5)];
            pts.extend(ellipse_points(r, 0.5, 0.5, 0.5, 0.5, 30.0, 330.0, 24));
            p.add(Shape::closed_line(pts, s));
        }
        Tool::Arc => {
            p.add(Shape::line(ellipse_points(r, 0.5, 0.7, 0.5, 0.55, 180.0, 360.0, 20), s));
        }
        Tool::Freehand => {
            let pts: Vec<Pos2> = (0..=24)
                .map(|i| {
                    let t = i as f32 / 24.0;
                    u(r, t, 0.5 + 0.35 * (t * 11.0).sin() * (1.0 - 0.5 * t))
                })
                .collect();
            p.add(Shape::line(pts, s));
        }
        Tool::Text => {
            let f = egui::FontId::proportional(r.height() * 1.25);
            p.text(r.center(), egui::Align2::CENTER_CENTER, "A", f, c);
        }
        Tool::Zoom => {
            let ctr = u(r, 0.4, 0.4);
            p.circle_stroke(ctr, r.width() * 0.35, s);
            p.line_segment([u(r, 0.65, 0.65), u(r, 1.0, 1.0)], Stroke::new(2.5, c));
        }
    }
}

pub fn paint_view_action(p: &Painter, r: Rect, c: Color32, a: ViewAction) {
    let s = Stroke::new(1.5, c);
    match a {
        ViewAction::ActualSize => {
            p.text(r.center(), egui::Align2::CENTER_CENTER, "1:1", egui::FontId::proportional(r.height() * 0.75), c);
        }
        ViewAction::ViewPage => {
            let page = Rect::from_min_max(u(r, 0.2, 0.0), u(r, 0.8, 1.0));
            p.rect_stroke(page, 0.0, s, egui::StrokeKind::Middle);
            for (x0, y0, dx, dy) in
                [(0.0, 0.0, 1.0, 1.0), (1.0, 0.0, -1.0, 1.0), (0.0, 1.0, 1.0, -1.0), (1.0, 1.0, -1.0, -1.0)]
            {
                let a = u(r, x0, y0);
                p.line_segment([a, a + vec2(dx * 4.0, dy * 4.0)], Stroke::new(1.0, c));
            }
        }
        ViewAction::Previous => {
            p.add(Shape::line(ellipse_points(r, 0.5, 0.55, 0.42, 0.4, 180.0, 400.0, 20), s));
            let tip = u(r, 0.08, 0.55);
            p.add(Shape::convex_polygon(
                vec![tip + vec2(-4.0, -3.0), tip + vec2(4.0, -3.0), tip + vec2(0.0, 3.0)],
                c,
                Stroke::NONE,
            ));
        }
        ViewAction::Redraw => {
            p.add(Shape::line(ellipse_points(r, 0.5, 0.5, 0.42, 0.42, -60.0, 240.0, 24), s));
            let tip = u(r, 0.5 + 0.42 * (-60f32).to_radians().cos(), 0.5 + 0.42 * (-60f32).to_radians().sin());
            p.add(Shape::convex_polygon(
                vec![tip + vec2(-5.0, -1.0), tip + vec2(2.0, -5.0), tip + vec2(2.0, 3.0)],
                c,
                Stroke::NONE,
            ));
        }
    }
}
