//! Fill editor dialogs (hatch, bitmap pattern, gradient) with live previews drawn by
//! the real renderer.

use eframe::egui::{self, color_picker, Color32, RichText, Stroke, TextureHandle, TextureOptions};
use rgdraw_core::kurbo::{Affine, Point, Rect};
use rgdraw_core::model::*;
use rgdraw_core::{Color, Document};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FillKind {
    Hatch,
    Pattern,
    Gradient,
}

pub enum Outcome {
    Open,
    Ok,
    Cancel,
}

pub struct FillEditor {
    pub kind: FillKind,
    pub fill: Fill,
    pub background: Background,
    preview: Option<(String, TextureHandle)>,
}

/// Named 8x8 patterns (top row first, high bit on the left). Our own selection.
pub const PATTERNS: &[(&str, [u8; 8])] = &[
    ("Checks", [0xcc, 0xcc, 0x33, 0x33, 0xcc, 0xcc, 0x33, 0x33]),
    ("Fine checks", [0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55]),
    ("Dots", [0x00, 0x00, 0x18, 0x18, 0x00, 0x00, 0x81, 0x81]),
    ("Bricks", [0xff, 0x80, 0x80, 0x80, 0xff, 0x08, 0x08, 0x08]),
    ("Grid", [0xff, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80]),
    ("Diamonds", [0x10, 0x28, 0x44, 0x82, 0x44, 0x28, 0x10, 0x00]),
    ("Weave", [0xf0, 0x70, 0x30, 0x10, 0x0f, 0x07, 0x03, 0x01]),
    ("Scales", [0x81, 0x42, 0x24, 0x18, 0x18, 0x24, 0x42, 0x81]),
    ("Sparse", [0x80, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00]),
];

fn c32(c: Color) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

fn from32(c: Color32) -> Color {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Color::rgba(r, g, b, a)
}

/// A colour button bound to a model colour.
fn color_button(ui: &mut egui::Ui, c: &mut Color) -> bool {
    let mut x = c32(*c);
    let changed = color_picker::color_edit_button_srgba(ui, &mut x, color_picker::Alpha::OnlyBlend).changed();
    if changed {
        *c = from32(x);
    }
    changed
}

fn main_color(f: &Fill) -> Color {
    match f {
        Fill::Solid(c) => *c,
        Fill::Hatch { color, .. } | Fill::Pattern { color, .. } => *color,
        Fill::Gradient(g) => g.stops.first().map_or(Color::BLACK, |s| s.1),
        Fill::None => Color::BLACK,
    }
}

/// Linear gradient angle (degrees, clockwise from pointing right).
fn linear_angle(start: Point, end: Point) -> f64 {
    let d = end - start;
    d.y.atan2(d.x).to_degrees().rem_euclid(360.0)
}

impl FillEditor {
    /// Start editing `kind`, keeping as much of the current fill as fits.
    pub fn new(kind: FillKind, current: &Fill, background: Background) -> FillEditor {
        let c = main_color(current);
        let fill = match (kind, current) {
            (FillKind::Hatch, Fill::Hatch { .. })
            | (FillKind::Pattern, Fill::Pattern { .. })
            | (FillKind::Gradient, Fill::Gradient(_)) => current.clone(),
            (FillKind::Hatch, _) => Fill::Hatch { style: HatchStyle::DiagonalCross, color: c },
            (FillKind::Pattern, _) => Fill::Pattern { bits: PATTERNS[0].1, color: c },
            (FillKind::Gradient, _) => {
                let other = if background.color == c { Color::WHITE } else { background.color };
                Fill::Gradient(Gradient::linear(0.0, c, other))
            }
        };
        FillEditor { kind, fill, background, preview: None }
    }

    pub fn title(&self) -> &'static str {
        match self.kind {
            FillKind::Hatch => "Hatch Fill",
            FillKind::Pattern => "Bitmap Pattern Fill",
            FillKind::Gradient => "Gradient Fill",
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Outcome {
        let mut result = Outcome::Open;
        let mut open = true;
        crate::app::dialog(ctx, self.title()).open(&mut open).resizable(false).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| match self.kind {
                    FillKind::Hatch => self.hatch_ui(ui),
                    FillKind::Pattern => self.pattern_ui(ui),
                    FillKind::Gradient => self.gradient_ui(ui),
                });
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new("Preview").weak());
                    self.preview_ui(ui);
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    result = Outcome::Ok;
                }
                if ui.button("Cancel").clicked() {
                    result = Outcome::Cancel;
                }
                ui.label(RichText::new("Applies to new symbols and to the selection").small().weak());
            });
        });
        if !open {
            result = Outcome::Cancel;
        }
        result
    }

    fn background_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("Background");
            color_button(ui, &mut self.background.color);
            ui.checkbox(&mut self.background.opaque, "Opaque").on_hover_text(
                "Paint the background colour between the lines; otherwise what's underneath shows through",
            );
        });
    }

    fn hatch_ui(&mut self, ui: &mut egui::Ui) {
        let Fill::Hatch { style, color } = &mut self.fill else { return };
        ui.label("Style");
        egui::Grid::new("hatches").num_columns(2).show(ui, |ui| {
            for (k, h) in HatchStyle::ALL.into_iter().enumerate() {
                let name = h.keyword().replace('-', " ");
                let name = name[..1].to_uppercase() + &name[1..];
                ui.selectable_value(style, h, name);
                if k % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Lines");
            color_button(ui, color);
        });
        self.background_ui(ui);
    }

    fn pattern_ui(&mut self, ui: &mut egui::Ui) {
        let Fill::Pattern { bits, color } = &mut self.fill else { return };
        ui.label("Click squares to change the pattern");
        let cell = 18.0;
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(cell * 8.0, cell * 8.0), egui::Sense::click_and_drag());
        let p = ui.painter();
        for (y, row) in bits.iter().enumerate() {
            for x in 0..8 {
                let r = egui::Rect::from_min_size(
                    rect.min + egui::vec2(x as f32 * cell, y as f32 * cell),
                    egui::vec2(cell, cell),
                );
                let on = row & (0x80 >> x) != 0;
                p.rect(
                    r.shrink(1.0),
                    1.0,
                    if on { c32(*color) } else { c32(self.background.color) },
                    Stroke::new(1.0, Color32::from_gray(170)),
                    egui::StrokeKind::Inside,
                );
            }
        }
        if resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let v = (pos - rect.min) / cell;
                let (x, y) = (v.x as usize, v.y as usize);
                if x < 8 && y < 8 {
                    bits[y] ^= 0x80 >> x;
                }
            }
        }
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("presets").selected_text("Presets").show_ui(ui, |ui| {
                for (name, b) in PATTERNS {
                    if ui.selectable_label(bits == b, *name).clicked() {
                        *bits = *b;
                    }
                }
            });
            if ui.button("Invert").clicked() {
                for b in bits.iter_mut() {
                    *b = !*b;
                }
            }
            if ui.button("Clear").clicked() {
                *bits = [0; 8];
            }
        });
        ui.horizontal(|ui| {
            ui.label("Pattern colour");
            color_button(ui, color);
        });
        self.background_ui(ui);
    }

    fn gradient_ui(&mut self, ui: &mut egui::Ui) {
        let Fill::Gradient(g) = &mut self.fill else { return };
        let linear = matches!(g.kind, GradientKind::Linear { .. });
        ui.horizontal(|ui| {
            if ui.selectable_label(linear, "Linear").clicked() && !linear {
                g.kind = Gradient::linear(0.0, Color::BLACK, Color::BLACK).kind;
            }
            if ui.selectable_label(!linear, "Radial").clicked() && linear {
                g.kind =
                    GradientKind::Radial { center: Point::new(0.5, 0.5), radius: 0.5, focus: Point::new(0.5, 0.5) };
            }
        });
        match &mut g.kind {
            GradientKind::Linear { start, end } => {
                let mut a = linear_angle(*start, *end);
                ui.horizontal(|ui| {
                    ui.label("Angle");
                    if ui.add(egui::Slider::new(&mut a, 0.0..=359.0).suffix("°").step_by(1.0)).changed() {
                        let k = Gradient::linear(a, Color::BLACK, Color::BLACK).kind;
                        if let GradientKind::Linear { start: s, end: e } = k {
                            *start = s;
                            *end = e;
                        }
                    }
                });
            }
            GradientKind::Radial { center, radius, focus } => {
                let pct = |ui: &mut egui::Ui, label: &str, v: &mut f64| {
                    ui.horizontal(|ui| {
                        ui.label(label);
                        let mut p = *v * 100.0;
                        if ui
                            .add(
                                egui::DragValue::new(&mut p)
                                    .range(-50.0..=150.0)
                                    .speed(0.5)
                                    .max_decimals(0)
                                    .suffix("%"),
                            )
                            .changed()
                        {
                            *v = p / 100.0;
                        }
                    });
                };
                let moved_center = (center.x, center.y);
                pct(ui, "Centre across", &mut center.x);
                pct(ui, "Centre down", &mut center.y);
                pct(ui, "Radius", radius);
                *radius = radius.max(0.01);
                // The focus follows the centre unless set separately.
                let d = (center.x - moved_center.0, center.y - moved_center.1);
                focus.x += d.0;
                focus.y += d.1;
                pct(ui, "Highlight across", &mut focus.x);
                pct(ui, "Highlight down", &mut focus.y);
            }
        }
        ui.add_space(4.0);
        ui.label("Colours (position along the gradient)");
        let n = g.stops.len();
        let mut remove = None;
        for (i, (off, c)) in g.stops.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                color_button(ui, c);
                let mut p = *off * 100.0;
                if ui.add(egui::Slider::new(&mut p, 0.0..=100.0).suffix("%").step_by(1.0)).changed() {
                    *off = p / 100.0;
                }
                if n > 2 && ui.small_button("✕").on_hover_text("Remove this colour").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            g.stops.remove(i);
        }
        ui.horizontal(|ui| {
            if ui.button("Add colour").clicked() {
                // Halfway between the two stops with the widest gap.
                g.stops.sort_by(|a, b| a.0.total_cmp(&b.0));
                let (k, _) = g
                    .stops
                    .windows(2)
                    .enumerate()
                    .max_by(|a, b| (a.1[1].0 - a.1[0].0).total_cmp(&(b.1[1].0 - b.1[0].0)))
                    .unwrap_or((0, &g.stops[..]));
                let (a, b) = (g.stops[k], g.stops[(k + 1).min(g.stops.len() - 1)]);
                g.stops.insert(k + 1, ((a.0 + b.0) / 2.0, rgdraw_core::blend::lerp_color(a.1, b.1, 0.5)));
            }
            if ui.button("Reverse").clicked() {
                for s in g.stops.iter_mut() {
                    s.0 = 1.0 - s.0;
                }
                g.stops.reverse();
            }
        });
        ui.horizontal(|ui| {
            ui.label("Presets");
            for (name, stops) in [
                (
                    "Sunset",
                    vec![
                        (0.0, Color::rgb(255, 214, 0)),
                        (0.5, Color::rgb(255, 94, 58)),
                        (1.0, Color::rgb(120, 20, 110)),
                    ],
                ),
                (
                    "Chrome",
                    vec![
                        (0.0, Color::rgb(250, 250, 250)),
                        (0.45, Color::rgb(120, 125, 135)),
                        (0.55, Color::rgb(70, 72, 80)),
                        (1.0, Color::rgb(230, 232, 236)),
                    ],
                ),
                ("Sky", vec![(0.0, Color::rgb(20, 70, 160)), (1.0, Color::rgb(190, 225, 255))]),
                (
                    "Rainbow",
                    vec![
                        (0.0, Color::rgb(230, 0, 0)),
                        (0.2, Color::rgb(255, 150, 0)),
                        (0.4, Color::rgb(240, 220, 0)),
                        (0.6, Color::rgb(0, 170, 60)),
                        (0.8, Color::rgb(0, 90, 220)),
                        (1.0, Color::rgb(130, 0, 170)),
                    ],
                ),
            ] {
                if ui.small_button(name).clicked() {
                    g.stops = stops;
                }
            }
        });
        g.stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    }

    /// A sample rectangle and ellipse filled with the current settings.
    fn preview_ui(&mut self, ui: &mut egui::Ui) {
        let (w, h) = (200u32, 150u32);
        let key = format!("{:?}{:?}", self.fill, self.background);
        if self.preview.as_ref().is_none_or(|(k, _)| *k != key) {
            let mut doc = Document::new();
            // Stripes behind show whether the background is opaque.
            for i in 0..5 {
                let mut s = Symbol::new(SymbolKind::Rect {
                    rect: Rect::new(0.0, i as f64 * 30.0, 200.0, i as f64 * 30.0 + 12.0),
                    rx: 0.0,
                    ry: 0.0,
                });
                s.style.fill = Fill::Solid(Color::rgb(210, 220, 235));
                s.style.line.visible = false;
                doc.symbols.push(s);
            }
            let mut st = Style { fill: self.fill.clone(), background: self.background, ..Style::default() };
            st.line.width = LineWidth::Width(1.5);
            doc.symbols.push(
                Symbol::new(SymbolKind::Rect { rect: Rect::new(10.0, 10.0, 120.0, 100.0), rx: 6.0, ry: 6.0 })
                    .with_style(st.clone()),
            );
            doc.symbols.push(
                Symbol::new(SymbolKind::Ellipse { center: Point::new(140.0, 95.0), rx: 50.0, ry: 45.0 }).with_style(st),
            );
            let ppp = ui.ctx().pixels_per_point();
            let (pw, ph) = ((w as f32 * ppp) as u32, (h as f32 * ppp) as u32);
            if let Some(mut pm) = rgdraw_render::tiny_skia::Pixmap::new(pw, ph) {
                pm.fill(rgdraw_render::tiny_skia::Color::WHITE);
                rgdraw_render::render(&doc, &mut pm.as_mut(), Affine::scale(ppp as f64), &Default::default());
                let img = egui::ColorImage::from_rgba_premultiplied([pw as usize, ph as usize], pm.data());
                let tex = ui.ctx().load_texture("fill-preview", img, TextureOptions::LINEAR);
                self.preview = Some((key, tex));
            }
        }
        if let Some((_, t)) = &self.preview {
            ui.image((t.id(), egui::vec2(w as f32, h as f32)));
        }
    }
}

/// Change > Blend settings.
pub struct BlendDialog {
    pub steps: u32,
    pub reverse: bool,
}

/// Change > Background settings.
pub struct BackgroundDialog {
    pub background: Background,
}

pub fn blend_ui(ctx: &egui::Context, d: &mut BlendDialog) -> Outcome {
    let mut r = Outcome::Open;
    crate::app::dialog(ctx, "Blend").resizable(false).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label("Steps");
            ui.add(egui::DragValue::new(&mut d.steps).range(1..=100));
        });
        ui.checkbox(&mut d.reverse, "Reverse points")
            .on_hover_text("Run the second symbol's outline the other way; use it if the blend twists");
        ui.label(
            RichText::new("Makes the in-between symbols and groups them with the two you selected.").small().weak(),
        );
        ui.horizontal(|ui| {
            if ui.button("OK").clicked() {
                r = Outcome::Ok;
            }
            if ui.button("Cancel").clicked() {
                r = Outcome::Cancel;
            }
        });
    });
    r
}

pub fn background_ui(ctx: &egui::Context, d: &mut BackgroundDialog) -> Outcome {
    let mut r = Outcome::Open;
    crate::app::dialog(ctx, "Background").resizable(false).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label("Background colour");
            color_button(ui, &mut d.background.color);
        });
        ui.radio_value(&mut d.background.opaque, true, "Opaque: fills the gaps in hatches and patterns");
        ui.radio_value(&mut d.background.opaque, false, "Transparent: what's underneath shows through");
        ui.horizontal(|ui| {
            if ui.button("OK").clicked() {
                r = Outcome::Ok;
            }
            if ui.button("Cancel").clicked() {
                r = Outcome::Cancel;
            }
        });
    });
    r
}
