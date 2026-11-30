//! Snapping and alignment guides (additions to Draw 3, after TraceDraw): their
//! settings, the Preferences > Snapping and Guides dialog, drawing guides and
//! snap marks on the canvas, and the settings file that keeps preferences
//! between sessions.

use crate::canvas::Canvas;
use eframe::egui::{self, pos2, vec2, Color32, FontId, Painter, Pos2, RichText, Stroke};
use rgdraw_core::guides::{GuideOptions, Mark};
use rgdraw_core::model::{Units, PX_PER_CM, PX_PER_INCH};
use rgdraw_core::snap::{Snap, SnapKind, SnapModes, SnapOptions};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuideLine {
    Solid,
    Dashed,
    Dotted,
}

impl GuideLine {
    pub fn label(self) -> &'static str {
        match self {
            GuideLine::Solid => "Solid",
            GuideLine::Dashed => "Dashed",
            GuideLine::Dotted => "Dotted",
        }
    }
}

/// Default guide colour (as in TraceDraw).
pub const GUIDE_COLOUR: [u8; 3] = [230, 40, 145];
/// Snap marks and tips.
pub const SNAP_COLOUR: Color32 = Color32::from_rgb(0, 110, 210);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Assist {
    pub snap: SnapOptions,
    pub guides: GuideOptions,
    pub colour: [u8; 3],
    pub line: GuideLine,
}

impl Default for Assist {
    fn default() -> Self {
        Assist {
            snap: SnapOptions::default(),
            guides: GuideOptions::default(),
            colour: GUIDE_COLOUR,
            line: GuideLine::Solid,
        }
    }
}

// ---- Painting ------------------------------------------------------------------------

/// A mode's symbol, as in the dialog's list and at the point snapped to.
pub fn paint_snap_icon(p: &Painter, c: Pos2, kind: SnapKind, size: f32, stroke: Stroke) {
    let h = size / 2.0;
    let sq = egui::Rect::from_center_size(c, vec2(size, size));
    match kind {
        SnapKind::Node => {
            p.rect_stroke(sq, 0.0, stroke, egui::StrokeKind::Middle);
        }
        SnapKind::Intersection => {
            p.line_segment([sq.left_top(), sq.right_bottom()], stroke);
            p.line_segment([sq.right_top(), sq.left_bottom()], stroke);
        }
        SnapKind::Midpoint => {
            let pts = vec![pos2(c.x, c.y - h), pos2(c.x + h, c.y + h), pos2(c.x - h, c.y + h), pos2(c.x, c.y - h)];
            p.add(egui::Shape::line(pts, stroke));
        }
        SnapKind::Quadrant => {
            let pts = vec![
                pos2(c.x, c.y - h),
                pos2(c.x + h, c.y),
                pos2(c.x, c.y + h),
                pos2(c.x - h, c.y),
                pos2(c.x, c.y - h),
            ];
            p.add(egui::Shape::line(pts, stroke));
        }
        SnapKind::Tangent => {
            let r = h * 0.75;
            p.circle_stroke(pos2(c.x, c.y + h - r), r, stroke);
            p.line_segment([pos2(c.x - h, c.y + h - 2.0 * r), pos2(c.x + h, c.y + h - 2.0 * r)], stroke);
        }
        SnapKind::Perpendicular => {
            p.line_segment([pos2(c.x - h, c.y + h), pos2(c.x + h, c.y + h)], stroke);
            p.line_segment([pos2(c.x, c.y - h), pos2(c.x, c.y + h)], stroke);
        }
        SnapKind::Edge => {
            let inner = sq.shrink(h * 0.3);
            p.rect_stroke(inner, 0.0, stroke, egui::StrokeKind::Middle);
            for (a, b) in [
                (pos2(c.x, sq.top()), pos2(c.x, inner.top())),
                (pos2(c.x, sq.bottom()), pos2(c.x, inner.bottom())),
                (pos2(sq.left(), c.y), pos2(inner.left(), c.y)),
                (pos2(sq.right(), c.y), pos2(inner.right(), c.y)),
            ] {
                p.line_segment([a, b], stroke);
            }
        }
        SnapKind::Center => {
            p.circle_stroke(c, h, stroke);
            p.line_segment([pos2(c.x - h, c.y), pos2(c.x + h, c.y)], stroke);
            p.line_segment([pos2(c.x, c.y - h), pos2(c.x, c.y + h)], stroke);
        }
        SnapKind::TextBaseline => {
            p.line_segment([pos2(c.x - h * 0.6, c.y - h), pos2(c.x + h * 0.6, c.y - h)], stroke);
            p.line_segment([pos2(c.x, c.y - h), pos2(c.x, c.y + h * 0.6)], stroke);
            p.line_segment([pos2(c.x - h, c.y + h), pos2(c.x + h, c.y + h)], stroke);
        }
        SnapKind::Grid | SnapKind::Pixel => {
            p.circle_filled(c, 2.0, stroke.color);
        }
    }
}

fn styled_line(p: &Painter, a: Pos2, b: Pos2, stroke: Stroke, line: GuideLine) {
    match line {
        GuideLine::Solid => {
            p.line_segment([a, b], stroke);
        }
        GuideLine::Dashed => {
            p.extend(egui::Shape::dashed_line(&[a, b], stroke, 6.0, 4.0));
        }
        GuideLine::Dotted => {
            p.extend(egui::Shape::dotted_line(&[a, b], stroke.color, 4.0, 0.9));
        }
    }
}

/// Draw alignment guides, gap and size marks, and the snap mark with its tip.
pub fn paint(p: &Painter, canvas: &Canvas, assist: &Assist, marks: &[Mark], hit: Option<&Snap>) {
    let [r, g, b] = assist.colour;
    let col = Color32::from_rgb(r, g, b);
    let stroke = Stroke::new(1.0, col);
    let tick = |a: Pos2, b: Pos2| {
        // Short ticks across the ends of a measurement line.
        let d = (b - a).normalized();
        let n = vec2(-d.y, d.x) * 4.0;
        p.line_segment([a - n, a + n], stroke);
        p.line_segment([b - n, b + n], stroke);
    };
    for m in marks {
        match *m {
            Mark::Line(a, b) => styled_line(p, canvas.to_screen(a), canvas.to_screen(b), stroke, assist.line),
            Mark::Gap(a, b) => {
                // A double-headed arrow, set off the centre line so a centre guide
                // doesn't hide it.
                let horizontal = (a.y - b.y).abs() < 1e-9;
                let off = if horizontal { vec2(0.0, 9.0) } else { vec2(9.0, 0.0) };
                let (a, b) = (canvas.to_screen(a) + off, canvas.to_screen(b) + off);
                if (b - a).length() > 6.0 {
                    let thick = Stroke::new(1.5, col);
                    p.line_segment([a, b], thick);
                    let d = (b - a).normalized() * 5.0;
                    let n = vec2(-d.y, d.x) * 0.6;
                    for (tip, back) in [(a, d), (b, -d)] {
                        p.add(egui::Shape::convex_polygon(
                            vec![tip, tip + back + n, tip + back - n],
                            col,
                            Stroke::NONE,
                        ));
                    }
                    tick(a, b);
                }
            }
            Mark::Size(a, b) => {
                // Just outside the edge: above a width, left of a height.
                let off = if (a.y - b.y).abs() < 1e-9 { vec2(0.0, -7.0) } else { vec2(-7.0, 0.0) };
                let (a, b) = (canvas.to_screen(a) + off, canvas.to_screen(b) + off);
                if (b - a).length() > 1.0 {
                    p.line_segment([a, b], stroke);
                    tick(a, b);
                }
            }
        }
    }
    if let Some(s) = hit {
        if assist.snap.marks && !matches!(s.kind, SnapKind::Grid | SnapKind::Pixel) {
            let c = canvas.to_screen(s.point);
            paint_snap_icon(p, c, s.kind, 10.0, Stroke::new(1.5, SNAP_COLOUR));
            if assist.snap.tip {
                let galley = p.layout_no_wrap(s.tip(), FontId::proportional(11.0), Color32::WHITE);
                let at = c + vec2(10.0, 10.0);
                let bg = egui::Rect::from_min_size(at, galley.size()).expand2(vec2(4.0, 2.0));
                p.rect_filled(bg, 3.0, SNAP_COLOUR.gamma_multiply(0.9));
                p.galley(at, galley, Color32::WHITE);
            }
        }
    }
}

// ---- The dialog ------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Snapping,
    Guides,
}

/// Preferences > Snapping and Guides: edits a copy, applied on OK.
pub struct AssistDialog {
    pub page: Page,
    pub assist: Assist,
    /// Snap to grid lives in the drawing (Preferences > Rulers and Grid).
    pub grid: bool,
}

pub enum DialogResult {
    Open,
    Cancel,
    Ok,
}

impl AssistDialog {
    pub fn new(page: Page, assist: Assist, grid: bool) -> Self {
        AssistDialog { page, assist, grid }
    }

    pub fn show(&mut self, ctx: &egui::Context, units: Units) -> DialogResult {
        let mut result = DialogResult::Open;
        crate::app::dialog(ctx, "Snapping and Guides").resizable(false).show(ctx, |ui| {
            // A fixed-size area: the divider between list and page would
            // otherwise stretch the window to the bottom of the screen.
            let size = vec2(560.0, 430.0);
            ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Min), |ui| {
                ui.set_min_size(size);
                ui.vertical(|ui| {
                    ui.set_width(130.0);
                    ui.selectable_value(&mut self.page, Page::Snapping, "Snapping");
                    ui.selectable_value(&mut self.page, Page::Guides, "Alignment Guides");
                });
                ui.separator();
                ui.vertical(|ui| match self.page {
                    Page::Snapping => self.snapping_ui(ui),
                    Page::Guides => self.guides_ui(ui, units),
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    result = DialogResult::Ok;
                }
                if ui.button("Cancel").clicked() {
                    result = DialogResult::Cancel;
                }
            });
        });
        result
    }

    fn snapping_ui(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.assist.snap;
        ui.checkbox(&mut s.objects, "Snap to objects (Alt+Z)");
        ui.checkbox(&mut s.page, "Snap to page").on_hover_text("Its corners, edge midpoints, centre and margins");
        ui.horizontal(|ui| {
            ui.add_space(22.0);
            ui.label("Snapping radius:");
            ui.add(egui::DragValue::new(&mut s.radius).range(2.0..=50.0).speed(0.2).suffix(" pixels"));
        });
        ui.checkbox(&mut self.grid, "Snap to grid").on_hover_text(
            "Saved with the drawing. Grid spacing: Preferences > Rulers and Grid. \
             Points on objects and the page win over the grid.",
        );
        ui.checkbox(&mut s.pixels, "Snap to pixels").on_hover_text("Whole px (1/96 inch) when nothing else applies");
        ui.checkbox(&mut s.marks, "Show snap location marks");
        ui.add_enabled_ui(s.marks, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(22.0);
                ui.checkbox(&mut s.tip, "Screen tip");
            });
        });
        ui.add_space(8.0);
        ui.label(RichText::new("Modes").strong());
        ui.add_enabled_ui(s.objects || s.page, |ui| {
            for k in SnapKind::MODES {
                ui.horizontal(|ui| {
                    ui.add_space(22.0);
                    let mut on = s.modes.get(k);
                    ui.checkbox(&mut on, "");
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
                    paint_snap_icon(ui.painter(), r.center(), k, 11.0, Stroke::new(1.3, ui.visuals().text_color()));
                    ui.label(k.label());
                    s.modes.set(k, on);
                })
                .response
                .on_hover_text(mode_help(k));
            }
            ui.horizontal(|ui| {
                ui.add_space(22.0);
                if ui.button("Select All").clicked() {
                    s.modes = SnapModes::ALL;
                }
                if ui.button("Deselect All").clicked() {
                    s.modes = SnapModes::NONE;
                }
            });
        });
    }

    fn guides_ui(&mut self, ui: &mut egui::Ui, units: Units) {
        let a = &mut self.assist;
        let g = &mut a.guides;
        ui.checkbox(&mut g.show, "Show alignment guides while moving, drawing and resizing");
        ui.add_enabled_ui(g.show, |ui| {
            ui.add_space(4.0);
            ui.label(RichText::new("Guides for").strong());
            indent(ui, |ui| {
                ui.radio_value(&mut g.each, false, "The selection as one object");
                ui.radio_value(&mut g.each, true, "Each selected object");
            });
            ui.label(RichText::new("Line up with").strong());
            indent(ui, |ui| {
                ui.checkbox(&mut g.edges, "Edges");
                ui.checkbox(&mut g.centres, "Centres");
                ui.checkbox(&mut g.page, "The page's edges, centre and margins");
                ui.checkbox(&mut g.spacing, "Equal spacing between objects");
                ui.checkbox(&mut g.sizes, "Equal sizes while drawing and resizing");
            });
            ui.label(RichText::new("Margins").strong());
            indent(ui, |ui| {
                ui.checkbox(&mut g.margins, "Margin lines around objects and the page");
                let (k, suffix, speed, max) = match units {
                    Units::Centimetres => (PX_PER_CM / 10.0, " mm", 0.1, 200.0),
                    Units::Inches => (PX_PER_INCH, " in", 0.01, 8.0),
                };
                ui.add_enabled_ui(g.margins, |ui| {
                    for (label, v) in [("Outside (offset):", &mut g.outside), ("Inside (inset):", &mut g.inside)] {
                        ui.horizontal(|ui| {
                            ui.add_sized([110.0, 18.0], egui::Label::new(label));
                            let mut shown = *v / k;
                            if ui
                                .add(
                                    egui::DragValue::new(&mut shown)
                                        .range(0.0..=max)
                                        .speed(speed)
                                        .max_decimals(2)
                                        .suffix(suffix),
                                )
                                .changed()
                            {
                                *v = shown * k;
                            }
                        });
                    }
                });
            });
            ui.label(RichText::new("Appearance").strong());
            indent(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add_sized([70.0, 18.0], egui::Label::new("Colour:"));
                    ui.color_edit_button_srgb(&mut a.colour);
                });
                ui.horizontal(|ui| {
                    ui.add_sized([70.0, 18.0], egui::Label::new("Line style:"));
                    egui::ComboBox::from_id_salt("guide-line").selected_text(a.line.label()).show_ui(ui, |ui| {
                        for l in [GuideLine::Solid, GuideLine::Dashed, GuideLine::Dotted] {
                            ui.selectable_value(&mut a.line, l, l.label());
                        }
                    });
                });
                if ui.button("Reset").on_hover_text("Default colour and line style").clicked() {
                    a.colour = GUIDE_COLOUR;
                    a.line = GuideLine::Solid;
                }
            });
        });
    }
}

fn indent(ui: &mut egui::Ui, f: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.add_space(22.0);
        ui.vertical(f);
    });
}

fn mode_help(k: SnapKind) -> &'static str {
    match k {
        SnapKind::Node => "Corners, ends and points of outlines",
        SnapKind::Intersection => "Where outlines cross",
        SnapKind::Midpoint => "Halfway along each segment",
        SnapKind::Quadrant => "The 3, 6, 9 and 12 o'clock points of ellipses, pies and arcs",
        SnapKind::Tangent => "While drawing a line: where a line from its start just touches a curve",
        SnapKind::Perpendicular => "While drawing a line: where a line from its start meets an outline at 90°",
        SnapKind::Edge => "Anywhere along an outline (when no point is in reach)",
        SnapKind::Center => "The centre of each object, and of the page",
        SnapKind::TextBaseline => "Along the baseline of each line of text",
        SnapKind::Grid | SnapKind::Pixel => "",
    }
}

// ---- Settings file -------------------------------------------------------------------

/// The folder that holds per-user settings folders: %APPDATA% on Windows,
/// ~/Library/Application Support on macOS, ~/.config elsewhere.
fn config_base() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        env("APPDATA")
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        env("XDG_CONFIG_HOME").or_else(|| env("HOME").map(|h| h.join(".config")))
    }
}

/// Where preferences are kept: %APPDATA%\RGDraw on Windows,
/// ~/Library/Application Support/RGDraw on macOS, ~/.config/rgdraw elsewhere.
pub fn settings_path() -> Option<std::path::PathBuf> {
    let name = if cfg!(any(windows, target_os = "macos")) { "RGDraw" } else { "rgdraw" };
    Some(config_base()?.join(name).join("settings.txt"))
}

/// Preferences saved before the app was renamed (it was called drawclone).
fn old_settings_path() -> Option<std::path::PathBuf> {
    Some(config_base()?.join("drawclone").join("settings.txt"))
}

/// Simple `key = value` lines.
pub struct Settings(pub Vec<(String, String)>);

impl Settings {
    pub fn load() -> Settings {
        let read = |p: Option<std::path::PathBuf>| p.and_then(|p| std::fs::read_to_string(p).ok());
        let text = read(settings_path()).or_else(|| read(old_settings_path())).unwrap_or_default();
        Settings::parse(&text)
    }

    pub fn parse(text: &str) -> Settings {
        Settings(
            text.lines()
                .filter_map(|l| l.split_once('='))
                .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
                .collect(),
        )
    }

    pub fn get(&self, k: &str) -> Option<&str> {
        self.0.iter().rev().find(|(key, _)| key == k).map(|(_, v)| v.as_str())
    }

    pub fn flag(&self, k: &str, v: &mut bool) {
        if let Some(s) = self.get(k) {
            *v = s == "true";
        }
    }

    pub fn num(&self, k: &str, v: &mut f64) {
        if let Some(n) = self.get(k).and_then(|s| s.parse::<f64>().ok()).filter(|n| n.is_finite()) {
            *v = n;
        }
    }

    pub fn set(&mut self, k: &str, v: impl ToString) {
        self.0.push((k.to_owned(), v.to_string()));
    }

    pub fn text(&self) -> String {
        let mut s = String::from("# RGDraw preferences\n");
        for (k, v) in &self.0 {
            s.push_str(&format!("{k} = {v}\n"));
        }
        s
    }

    pub fn save(&self) -> std::io::Result<()> {
        let Some(p) = settings_path() else { return Ok(()) };
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(p, self.text())
    }
}

const MODE_KEYS: [(SnapKind, &str); 9] = [
    (SnapKind::Node, "snap.node"),
    (SnapKind::Intersection, "snap.intersection"),
    (SnapKind::Midpoint, "snap.midpoint"),
    (SnapKind::Quadrant, "snap.quadrant"),
    (SnapKind::Tangent, "snap.tangent"),
    (SnapKind::Perpendicular, "snap.perpendicular"),
    (SnapKind::Edge, "snap.edge"),
    (SnapKind::Center, "snap.centre"),
    (SnapKind::TextBaseline, "snap.text-baseline"),
];

impl Assist {
    pub fn read(&mut self, s: &Settings) {
        let sn = &mut self.snap;
        s.flag("snap.objects", &mut sn.objects);
        s.flag("snap.page", &mut sn.page);
        s.num("snap.radius", &mut sn.radius);
        sn.radius = sn.radius.clamp(2.0, 50.0);
        s.flag("snap.pixels", &mut sn.pixels);
        s.flag("snap.marks", &mut sn.marks);
        s.flag("snap.tip", &mut sn.tip);
        for (k, key) in MODE_KEYS {
            let mut on = sn.modes.get(k);
            s.flag(key, &mut on);
            sn.modes.set(k, on);
        }
        let g = &mut self.guides;
        s.flag("guides.show", &mut g.show);
        s.flag("guides.each", &mut g.each);
        s.flag("guides.edges", &mut g.edges);
        s.flag("guides.centres", &mut g.centres);
        s.flag("guides.page", &mut g.page);
        s.flag("guides.spacing", &mut g.spacing);
        s.flag("guides.sizes", &mut g.sizes);
        s.flag("guides.margins", &mut g.margins);
        s.num("guides.outside", &mut g.outside);
        s.num("guides.inside", &mut g.inside);
        g.outside = g.outside.max(0.0);
        g.inside = g.inside.max(0.0);
        if let Some(c) = s.get("guides.colour").and_then(rgdraw_core::Color::parse) {
            self.colour = [c.r, c.g, c.b];
        }
        self.line = match s.get("guides.line") {
            Some("dashed") => GuideLine::Dashed,
            Some("dotted") => GuideLine::Dotted,
            Some("solid") => GuideLine::Solid,
            _ => self.line,
        };
    }

    pub fn write(&self, s: &mut Settings) {
        let sn = &self.snap;
        s.set("snap.objects", sn.objects);
        s.set("snap.page", sn.page);
        s.set("snap.radius", sn.radius);
        s.set("snap.pixels", sn.pixels);
        s.set("snap.marks", sn.marks);
        s.set("snap.tip", sn.tip);
        for (k, key) in MODE_KEYS {
            s.set(key, sn.modes.get(k));
        }
        let g = &self.guides;
        s.set("guides.show", g.show);
        s.set("guides.each", g.each);
        s.set("guides.edges", g.edges);
        s.set("guides.centres", g.centres);
        s.set("guides.page", g.page);
        s.set("guides.spacing", g.spacing);
        s.set("guides.sizes", g.sizes);
        s.set("guides.margins", g.margins);
        s.set("guides.outside", g.outside);
        s.set("guides.inside", g.inside);
        let [r, gr, b] = self.colour;
        s.set("guides.colour", format!("#{r:02x}{gr:02x}{b:02x}"));
        s.set("guides.line", self.line.label().to_ascii_lowercase());
    }
}

/// Status-bar summary, e.g. "Snap: objects, grid · Guides".
pub fn summary(a: &Assist, grid: bool) -> String {
    let mut on = Vec::new();
    if a.snap.objects {
        on.push("objects");
    }
    if a.snap.page {
        on.push("page");
    }
    if grid {
        on.push("grid");
    }
    let mut s = if on.is_empty() { "Snap off".to_owned() } else { format!("Snap: {}", on.join(", ")) };
    if a.guides.show {
        s.push_str(" · Guides");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip() {
        let mut a = Assist::default();
        a.snap.objects = true;
        a.snap.radius = 14.0;
        a.snap.modes.tangent = false;
        a.guides.each = true;
        a.guides.outside = 30.0;
        a.colour = [1, 2, 3];
        a.line = GuideLine::Dotted;
        let mut s = Settings(Vec::new());
        a.write(&mut s);
        let mut b = Assist::default();
        b.read(&Settings::parse(&s.text()));
        assert_eq!(a, b);
    }

    #[test]
    fn missing_or_bad_values_keep_defaults() {
        let mut a = Assist::default();
        a.read(&Settings::parse("snap.radius = lots\nguides.colour = nope\njunk line\n"));
        assert_eq!(a, Assist::default());
    }
}
