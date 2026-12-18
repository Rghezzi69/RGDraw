//! Application state, menus, palettes, dialogs and file handling.

use crate::assist::{self, Assist, AssistDialog, DialogResult, Settings};
use crate::canvas::{fmt_units, Canvas};
use crate::editor::Editor;
use crate::fills::{self, BackgroundDialog, BlendDialog, FillEditor, FillKind};
use crate::print;
use crate::tools::{self, icon_button, Tool, ViewAction, DRAW_TOOLS, POINTER_TOOLS, VIEW_ACTIONS};
use eframe::egui::{self, Button, Color32, Key, KeyboardShortcut, Modifiers, RichText, Stroke, Vec2};
use rgdraw_core::color::default_palette;
use rgdraw_core::edit::{self, Align, Selection, UndoMode};
use rgdraw_core::model::*;
use rgdraw_core::{palette, reshape, svg, Color, Document};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ColorTarget {
    Fill,
    Line,
    Background,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HandleSize {
    Small,
    Medium,
    Large,
}

/// Which keyboard scheme Ctrl+Z / Ctrl+V follow (SPEC section 3).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shortcuts {
    /// Draw 3: Ctrl+Z = Zoom, Ctrl+V = View Previous.
    Classic,
    /// Ctrl+Z = Undo, Ctrl+Y = Redo, Ctrl+X/C/V = Cut/Copy/Paste, Ctrl+A = Select All.
    Modern,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Prefs {
    pub handles: HandleSize,
    pub auto_scroll: bool,
    pub shortcuts: Shortcuts,
    pub undo: UndoMode,
    /// Snapping and alignment guides.
    pub assist: Assist,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            handles: HandleSize::Medium,
            auto_scroll: true,
            shortcuts: Shortcuts::Classic,
            undo: UndoMode::Classic,
            assist: Assist::default(),
        }
    }
}

impl Prefs {
    /// Preferences from the settings file, defaults where it says nothing.
    pub fn load() -> Prefs {
        let s = Settings::load();
        let handles = match s.get("handles") {
            Some("small") => HandleSize::Small,
            Some("large") => HandleSize::Large,
            _ => HandleSize::Medium,
        };
        let mut p = Prefs { handles, ..Prefs::default() };
        s.flag("auto-scroll", &mut p.auto_scroll);
        if s.get("shortcuts") == Some("modern") {
            p.shortcuts = Shortcuts::Modern;
        }
        if s.get("undo") == Some("multi-level") {
            p.undo = UndoMode::MultiLevel;
        }
        p.assist.read(&s);
        p
    }

    pub fn save(&self) -> std::io::Result<()> {
        let mut s = Settings(Vec::new());
        let handles = match self.handles {
            HandleSize::Small => "small",
            HandleSize::Medium => "medium",
            HandleSize::Large => "large",
        };
        s.set("handles", handles);
        s.set("auto-scroll", self.auto_scroll);
        s.set("shortcuts", if self.shortcuts == Shortcuts::Modern { "modern" } else { "classic" });
        s.set("undo", if self.undo == UndoMode::MultiLevel { "multi-level" } else { "classic" });
        self.assist.write(&mut s);
        s.save()
    }

    /// Handle size in screen points.
    pub fn handle_px(&self) -> f32 {
        match self.handles {
            HandleSize::Small => 5.0,
            HandleSize::Medium => 7.0,
            HandleSize::Large => 10.0,
        }
    }
}

/// Edit and Change commands, shared by menus and keyboard shortcuts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Cmd {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Delete,
    Duplicate,
    SelectAll,
    Align(Align),
    AlignRuler,
    Group,
    Ungroup,
    Connect,
    Disconnect,
    Front,
    Back,
    FlipH,
    FlipV,
    Name,
    ConvertToCurves,
    Justify(TextAlign),
    /// Fit Text to Curve, or Unfit when the selected text already follows a path.
    FitText,
    Paragraph,
    Blend,
    Background,
}

/// Change > Paragraph settings being edited.
struct ParagraphDialog {
    wrap: bool,
    /// Wrap width in px.
    width: f64,
    spacing: f64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ExportFormat {
    Png,
    Pdf,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ExportArea {
    Page,
    Drawing,
    Selection,
}

/// File > Export settings (remembered between exports).
#[derive(Clone, Copy, Debug)]
struct ExportSettings {
    format: ExportFormat,
    dpi: f64,
    area: ExportArea,
    transparent: bool,
}

enum Pending {
    New,
    Open(Option<PathBuf>),
    Exit,
}

struct PageDialog {
    page: Page,
    units: Units,
}

pub struct DrawApp {
    doc: Document,
    revision: u64,
    path: Option<PathBuf>,
    dirty: bool,
    canvas: Canvas,
    editor: Editor,
    tool: Tool,
    target: ColorTarget,
    /// Color tool settings that new symbols get.
    current: Style,
    /// Text tool settings for new text.
    current_font: Font,
    current_align: TextAlign,
    /// Last text symbol whose font was loaded into the text controls.
    shown_text: Option<usize>,
    palette_sel: Option<usize>,
    prefs: Prefs,
    warnings: Vec<String>,
    status: String,
    pending: Option<Pending>,
    allow_close: bool,
    error: Option<String>,
    page_dialog: Option<PageDialog>,
    rulers_dialog: Option<Rulers>,
    printing: print::Printing,
    print_request: Option<print::Request>,
    system_clipboard: crate::clipboard::SystemClipboard,
    /// Preferences as last written to the settings file.
    saved_prefs: Prefs,
    assist_dialog: Option<AssistDialog>,
    show_about: bool,
    show_keys: bool,
    show_help: bool,
    show_warnings: bool,
    show_edit_color: bool,
    /// Change > Name dialog: the name being edited.
    name_dialog: Option<String>,
    paragraph_dialog: Option<ParagraphDialog>,
    fill_editor: Option<FillEditor>,
    blend_dialog: Option<BlendDialog>,
    background_dialog: Option<BackgroundDialog>,
    export_settings: ExportSettings,
    export_dialog: Option<ExportSettings>,
    title: String,
}

impl DrawApp {
    pub fn new(cc: &eframe::CreationContext<'_>, file: Option<PathBuf>) -> Self {
        cc.egui_ctx.set_theme(egui::Theme::Light);
        rgdraw_render::text::install();
        // Reading the system font list takes a moment; do it while the window opens.
        std::thread::spawn(rgdraw_render::text::warm_up);
        let prefs = Prefs::load();
        let mut app = DrawApp {
            doc: Document::new(),
            revision: 0,
            path: None,
            dirty: false,
            canvas: Canvas::default(),
            editor: Editor::new(prefs.undo),
            tool: Tool::Select,
            target: ColorTarget::Fill,
            current: Style::default(),
            current_font: Font::default(),
            current_align: TextAlign::Left,
            shown_text: None,
            palette_sel: None,
            prefs,
            saved_prefs: prefs,
            assist_dialog: None,
            printing: print::Printing::default(),
            print_request: None,
            system_clipboard: crate::clipboard::SystemClipboard::default(),
            warnings: Vec::new(),
            status: String::new(),
            pending: None,
            allow_close: false,
            error: None,
            page_dialog: None,
            rulers_dialog: None,
            show_about: false,
            show_keys: false,
            show_help: false,
            show_warnings: false,
            show_edit_color: false,
            name_dialog: None,
            paragraph_dialog: None,
            fill_editor: None,
            blend_dialog: None,
            background_dialog: None,
            export_settings: ExportSettings {
                format: ExportFormat::Png,
                dpi: 300.0,
                area: ExportArea::Page,
                transparent: false,
            },
            export_dialog: None,
            title: String::new(),
        };
        if let Some(f) = file {
            app.load(&f);
        }
        app
    }

    fn changed(&mut self) {
        self.dirty = true;
        self.revision += 1;
    }

    /// Run an undoable command on the drawing and its selection.
    fn command(&mut self, f: impl FnOnce(&mut Document, &mut Selection)) {
        self.editor.history.record(&self.doc, &self.editor.selection);
        f(&mut self.doc, &mut self.editor.selection);
        self.editor.selection = edit::normalize(std::mem::take(&mut self.editor.selection), self.doc.symbols.len());
        self.changed();
    }

    fn has_selection(&self) -> bool {
        !self.editor.selection.is_empty()
    }

    fn set_tool(&mut self, t: Tool) {
        if t != self.tool {
            if self.editor.finish_text(&mut self.doc) {
                self.changed();
            }
            self.tool = t;
            self.editor.tool_changed();
        }
    }

    fn undo(&mut self) {
        if self.editor.history.undo(&mut self.doc, &mut self.editor.selection) {
            self.changed();
            self.status = "Undone".into();
        }
    }

    fn redo(&mut self) {
        if self.editor.history.redo(&mut self.doc, &mut self.editor.selection) {
            self.changed();
            self.status = "Redone".into();
        }
    }

    fn cut(&mut self) {
        if self.has_selection() {
            let sel = self.editor.selection.clone();
            self.editor.clipboard = edit::copy(&self.doc, &sel);
            self.system_clipboard.clear();
            self.command(|d, s| {
                edit::delete(d, s);
                s.clear();
            });
        }
    }

    fn copy(&mut self) {
        if self.has_selection() {
            self.editor.clipboard = edit::copy(&self.doc, &self.editor.selection);
            self.system_clipboard.clear();
            self.status = format!("Copied {} symbol(s)", self.editor.clipboard.len());
        }
    }

    /// Paste what was copied last: a picture from another program, or RGDraw
    /// objects (see clipboard.rs).
    fn paste(&mut self) {
        if let Some(png) = self.system_clipboard.picture() {
            match rgdraw_render::import::bitmap_symbol(&png, &self.doc.page) {
                Ok(mut sym) => {
                    // In the middle of what's on screen.
                    let view = self.canvas.rect();
                    let centre = self.canvas.to_page(view.center());
                    if let Some(b) = sym.bounds(rgdraw_core::kurbo::Affine::IDENTITY) {
                        sym.transform = rgdraw_core::kurbo::Affine::translate(centre - b.center()) * sym.transform;
                    }
                    sym.name = Some("Pasted picture".into());
                    self.command(|d, s| {
                        d.symbols.push(sym);
                        *s = vec![d.symbols.len() - 1];
                    });
                    self.set_tool(Tool::Select);
                    self.status = "Pasted a picture".into();
                }
                Err(e) => self.error = Some(format!("Couldn't paste the picture:\n{e}")),
            }
        } else if !self.editor.clipboard.is_empty() {
            let clip = self.editor.clipboard.clone();
            self.command(|d, s| *s = edit::paste(d, &clip, rgdraw_core::kurbo::Vec2::ZERO));
        } else {
            self.status = "Nothing to paste: copy some objects or a picture first".into();
        }
    }

    fn delete(&mut self) {
        if self.has_selection() {
            self.command(|d, s| {
                edit::delete(d, s);
                s.clear();
            });
        }
    }

    fn select_all(&mut self) {
        self.editor.selection = (0..self.doc.symbols.len()).collect();
    }

    fn file_name(&self) -> String {
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled".into())
    }

    fn palette(&self) -> Vec<Color> {
        if self.doc.palette.is_empty() {
            default_palette()
        } else {
            self.doc.palette.clone()
        }
    }

    /// The palette becomes part of the document the first time it's edited.
    fn palette_mut(&mut self) -> &mut Vec<Color> {
        if self.doc.palette.is_empty() {
            self.doc.palette = default_palette();
        }
        &mut self.doc.palette
    }

    // ---- files -------------------------------------------------------------------

    fn request(&mut self, p: Pending) {
        if self.dirty {
            self.pending = Some(p);
        } else {
            self.perform(p);
        }
    }

    fn perform(&mut self, p: Pending) {
        match p {
            Pending::New => {
                self.doc = Document::new();
                self.path = None;
                self.dirty = false;
                self.revision += 1;
                self.warnings.clear();
                self.palette_sel = None;
                self.editor.reset();
                self.canvas.fit_pending = true;
                self.status = "New drawing".into();
            }
            Pending::Open(path) => {
                let path = path.or_else(|| {
                    rfd::FileDialog::new()
                        .add_filter("SVG drawing", &["svg"])
                        .add_filter("All files", &["*"])
                        .set_title("Open drawing")
                        .pick_file()
                });
                if let Some(p) = path {
                    self.load(&p);
                }
            }
            Pending::Exit => {
                self.allow_close = true;
            }
        }
    }

    fn load(&mut self, path: &Path) {
        let text = match std::fs::read(path) {
            Ok(b) => String::from_utf8_lossy(&b).into_owned(),
            Err(e) => {
                self.error = Some(format!("Couldn't open {}:\n{e}", path.display()));
                return;
            }
        };
        match svg::read_svg(&text) {
            Ok(r) => {
                self.doc = r.document;
                self.warnings = r.warnings;
                self.path = Some(path.to_path_buf());
                self.dirty = false;
                self.revision += 1;
                self.palette_sel = None;
                self.editor.reset();
                self.canvas.fit_pending = true;
                self.status = if self.warnings.is_empty() {
                    format!("Opened {}", self.file_name())
                } else {
                    format!(
                        "Opened {} with {} note(s) about unsupported features",
                        self.file_name(),
                        self.warnings.len()
                    )
                };
            }
            Err(e) => self.error = Some(format!("Couldn't open {}:\n{e}", path.display())),
        }
    }

    /// Returns true if the drawing was saved.
    fn save(&mut self) -> bool {
        match self.path.clone() {
            Some(p) => self.write_to(&p),
            None => self.save_as(),
        }
    }

    fn save_as(&mut self) -> bool {
        let mut dlg = rfd::FileDialog::new().add_filter("SVG drawing", &["svg"]).set_title("Save drawing as");
        dlg = dlg.set_file_name(format!("{}.svg", self.file_name().trim_end_matches(".svg")));
        if let Some(dir) = self.path.as_ref().and_then(|p| p.parent()) {
            dlg = dlg.set_directory(dir);
        }
        match dlg.save_file() {
            Some(mut p) => {
                if p.extension().is_none() {
                    p.set_extension("svg");
                }
                self.write_to(&p)
            }
            None => false,
        }
    }

    fn write_to(&mut self, p: &Path) -> bool {
        match std::fs::write(p, svg::write_svg(&self.doc)) {
            Ok(()) => {
                self.path = Some(p.to_path_buf());
                self.dirty = false;
                self.status = format!("Saved {}", self.file_name());
                true
            }
            Err(e) => {
                self.error = Some(format!("Couldn't save {}:\n{e}", p.display()));
                false
            }
        }
    }

    fn import_dialog(&mut self) {
        let mut dlg =
            rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg"]).set_title("Import picture");
        if let Some(dir) = self.path.as_ref().and_then(|p| p.parent()) {
            dlg = dlg.set_directory(dir);
        }
        if let Some(p) = dlg.pick_file() {
            self.import_file(&p);
        }
    }

    /// Place a PNG or JPEG in the drawing (embedded), centred on the page.
    fn import_file(&mut self, path: &Path) {
        let result = std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| rgdraw_render::import::bitmap_symbol(&bytes, &self.doc.page));
        match result {
            Ok(mut sym) => {
                sym.name = path.file_name().map(|n| n.to_string_lossy().into_owned());
                self.command(|d, s| {
                    d.symbols.push(sym);
                    *s = vec![d.symbols.len() - 1];
                });
                self.set_tool(Tool::Select);
                self.status = format!(
                    "Imported {}",
                    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
                );
            }
            Err(e) => self.error = Some(format!("Couldn't import {}:\n{e}", path.display())),
        }
    }

    /// The page area an export covers.
    fn export_area(&self, a: ExportArea) -> Option<rgdraw_core::kurbo::Rect> {
        // A little room for line widths and arrowheads, which bounds leave out.
        let pad = |r: rgdraw_core::kurbo::Rect| r.inflate(6.0, 6.0);
        match a {
            ExportArea::Page => Some(self.doc.page.rect()),
            ExportArea::Drawing => self.doc.content_bounds().map(pad),
            ExportArea::Selection => edit::selection_bounds(&self.doc, &self.editor.selection).map(pad),
        }
    }

    fn export_ui(&mut self, ctx: &egui::Context) {
        let Some(mut st) = self.export_dialog else { return };
        let mut close = false;
        let mut go = false;
        let has_sel = self.has_selection();
        let has_drawing = !self.doc.symbols.is_empty();
        dialog(ctx, "Export").resizable(false).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Format");
                ui.radio_value(&mut st.format, ExportFormat::Png, "PNG picture");
                ui.radio_value(&mut st.format, ExportFormat::Pdf, "PDF (vector, for printing and sharing)");
            });
            if st.format == ExportFormat::Png {
                ui.horizontal(|ui| {
                    ui.label("Area");
                    ui.radio_value(&mut st.area, ExportArea::Page, "Whole page");
                    ui.add_enabled_ui(has_drawing, |ui| {
                        ui.radio_value(&mut st.area, ExportArea::Drawing, "Drawing only")
                    });
                    ui.add_enabled_ui(has_sel, |ui| {
                        ui.radio_value(&mut st.area, ExportArea::Selection, "Selection only")
                    });
                });
                ui.horizontal(|ui| {
                    ui.label("Resolution");
                    for d in [72.0, 96.0, 150.0, 300.0, 600.0] {
                        ui.selectable_value(&mut st.dpi, d, format!("{d}"));
                    }
                    ui.add(egui::DragValue::new(&mut st.dpi).range(10.0..=2400.0).speed(1.0).suffix(" dpi"));
                });
                ui.checkbox(&mut st.transparent, "Transparent background (otherwise white)");
                if let Some(area) = self.export_area(st.area) {
                    let (w, h) = rgdraw_render::export::png_size(area, st.dpi);
                    let mb = w as f64 * h as f64 * 4.0 / 1e6;
                    ui.label(RichText::new(format!("{w} × {h} pixels ({mb:.0} MB in memory while exporting)")).weak());
                }
            } else {
                ui.label(
                    RichText::new("The whole page, as vectors with the fonts embedded: sharp at any size.").weak(),
                );
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Export...").clicked() {
                    go = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        if (st.area == ExportArea::Selection && !has_sel) || (st.area == ExportArea::Drawing && !has_drawing) {
            st.area = ExportArea::Page;
        }
        self.export_dialog = Some(st);
        self.export_settings = st;
        if go {
            close = true;
            self.export(st);
        }
        if close {
            self.export_dialog = None;
        }
    }

    fn export(&mut self, st: ExportSettings) {
        let (ext, label) = match st.format {
            ExportFormat::Png => ("png", "PNG picture"),
            ExportFormat::Pdf => ("pdf", "PDF document"),
        };
        let stem = self.file_name().trim_end_matches(".svg").to_string();
        let mut dlg =
            rfd::FileDialog::new().add_filter(label, &[ext]).set_file_name(format!("{stem}.{ext}")).set_title("Export");
        if let Some(dir) = self.path.as_ref().and_then(|p| p.parent()) {
            dlg = dlg.set_directory(dir);
        }
        let Some(mut path) = dlg.save_file() else { return };
        if path.extension().is_none() {
            path.set_extension(ext);
        }
        let base = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf);
        let bytes = match st.format {
            ExportFormat::Png => match self.export_area(st.area) {
                Some(area) => rgdraw_render::export::png(&self.doc, area, st.dpi, st.transparent, base.as_deref()),
                None => Err("nothing to export".into()),
            },
            ExportFormat::Pdf => rgdraw_render::export::pdf(&self.doc, base.as_deref()),
        };
        match bytes.and_then(|b| std::fs::write(&path, b).map_err(|e| e.to_string())) {
            Ok(()) => self.status = format!("Exported {}", path.display()),
            Err(e) => self.error = Some(format!("Couldn't export {}:\n{e}", path.display())),
        }
    }

    /// What a print request prints: the page, or the area in the window.
    fn print_job(&self, req: print::Request) -> print::Job {
        use rgdraw_render::print::Fit;
        let (area, fit) = match req {
            print::Request::View => {
                let r = self.canvas.rect();
                let a = rgdraw_core::kurbo::Rect::from_points(self.canvas.to_page(r.min), self.canvas.to_page(r.max));
                (a, Fit::View)
            }
            _ => (self.doc.page.rect(), Fit::Page { reduce: self.doc.page.reduce_to_fit }),
        };
        print::Job {
            doc: self.doc.clone(),
            area,
            fit,
            title: self.file_name(),
            base_dir: self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf),
        }
    }

    fn print_outcome(&mut self, outcome: Option<print::Outcome>) {
        match outcome {
            Some(Ok(msg)) => self.status = msg,
            Some(Err(e)) => self.error = Some(e),
            None => {}
        }
    }

    fn toggle_snap_objects(&mut self) {
        let s = &mut self.prefs.assist.snap;
        s.objects = !s.objects;
        self.status = format!("Snap to objects {}", if s.objects { "on" } else { "off" });
    }

    fn toggle_guides(&mut self) {
        let g = &mut self.prefs.assist.guides;
        g.show = !g.show;
        self.status = format!("Alignment guides {}", if g.show { "on" } else { "off" });
    }

    fn assist_dialog(&mut self, ctx: &egui::Context) {
        let Some(d) = &mut self.assist_dialog else { return };
        match d.show(ctx, self.doc.rulers.units) {
            DialogResult::Open => {}
            DialogResult::Cancel => self.assist_dialog = None,
            DialogResult::Ok => {
                self.prefs.assist = d.assist;
                if d.grid != self.doc.rulers.snap {
                    self.doc.rulers.snap = d.grid;
                    self.changed();
                }
                self.assist_dialog = None;
            }
        }
    }

    fn open_palette(&mut self) {
        let Some(p) = rfd::FileDialog::new().add_filter("GIMP palette", &["gpl"]).set_title("Open palette").pick_file()
        else {
            return;
        };
        match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| palette::read_gpl(&t)) {
            Ok(colors) => {
                self.status = format!("Loaded {} colours", colors.len());
                self.doc.palette = colors;
                self.palette_sel = None;
                self.changed();
            }
            Err(e) => self.error = Some(format!("Couldn't open palette {}:\n{e}", p.display())),
        }
    }

    fn save_palette(&mut self) {
        let Some(mut p) = rfd::FileDialog::new()
            .add_filter("GIMP palette", &["gpl"])
            .set_file_name("palette.gpl")
            .set_title("Save palette")
            .save_file()
        else {
            return;
        };
        if p.extension().is_none() {
            p.set_extension("gpl");
        }
        let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        if let Err(e) = std::fs::write(&p, palette::write_gpl(&name, &self.palette())) {
            self.error = Some(format!("Couldn't save palette:\n{e}"));
        } else {
            self.status = format!("Saved palette {}", p.display());
        }
    }

    fn view_action(&mut self, a: ViewAction) {
        match a {
            ViewAction::ActualSize => self.canvas.actual_size(),
            ViewAction::ViewPage => self.canvas.view_page(&self.doc),
            ViewAction::Previous => self.canvas.previous(),
            ViewAction::Redraw => {
                self.canvas.invalidate();
                self.status = "Redrawn".into();
            }
        }
    }

    // ---- keyboard ----------------------------------------------------------------

    fn shortcuts(&mut self, ctx: &egui::Context) {
        // Don't steal keys from a text or number field being edited.
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let sc = |m: Modifiers, k: Key| KeyboardShortcut::new(m, k);
        let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_shortcut(&sc(m, k)));
        const NONE: Modifiers = Modifiers::NONE;
        const SHIFT: Modifiers = Modifiers::SHIFT;
        const CTRL: Modifiers = Modifiers::CTRL;
        const CMD: Modifiers = Modifiers::COMMAND;
        const ALT: Modifiers = Modifiers::ALT;

        // File and view.
        if pressed(CMD | SHIFT, Key::S) {
            self.save_as();
        }
        if pressed(CMD, Key::S) {
            self.save();
        }
        if pressed(CMD, Key::N) {
            self.request(Pending::New);
        }
        if pressed(CMD, Key::O) {
            self.request(Pending::Open(None));
        }
        if pressed(CMD, Key::Plus) || pressed(CMD, Key::Equals) {
            self.canvas.zoom_centered(2.0);
        }
        if pressed(CMD, Key::Minus) {
            self.canvas.zoom_centered(0.5);
        }

        // Scheme-dependent keys first, since they overlap with the shared ones.
        match self.prefs.shortcuts {
            Shortcuts::Classic => {
                if pressed(CTRL, Key::Z) {
                    self.set_tool(Tool::Zoom);
                }
            }
            Shortcuts::Modern => {
                for (m, k, c) in [
                    (CMD | SHIFT, Key::Z, Cmd::Redo),
                    (CMD, Key::Z, Cmd::Undo),
                    (CMD, Key::Y, Cmd::Redo),
                    (CMD, Key::A, Cmd::SelectAll),
                ] {
                    if pressed(m, k) {
                        self.run(c);
                    }
                }
            }
        }

        // In the Reshape tools, Del/Backspace/Ins act on the picked point.
        if crate::editor::is_reshape_tool(self.tool) && self.editor.has_point_selected() {
            for (k, delete) in [(Key::Delete, true), (Key::Backspace, true), (Key::Insert, false)] {
                if pressed(NONE, k) {
                    if let Some(out) = self.editor.point_key(&mut self.doc, self.tool, delete) {
                        if out.changed {
                            self.changed();
                        }
                        if let Some(st) = out.status {
                            self.status = st;
                        }
                    }
                }
            }
        }

        // Printing: Shift+F4 before F4 (extra Shift would match F4); Alt+F4 is
        // the system's Close.
        if pressed(SHIFT, Key::F4) || pressed(CMD, Key::P) {
            self.print_request = Some(print::Request::Page);
        }
        if !ctx.input(|i| i.modifiers.alt) && pressed(NONE, Key::F4) {
            self.print_request = Some(print::Request::View);
        }

        // Additions after TraceDraw: snapping and guides on and off.
        if pressed(ALT | SHIFT, Key::A) {
            self.toggle_guides();
        }
        if pressed(ALT, Key::Z) {
            self.toggle_snap_objects();
        }

        // Draw 3's keys (SPEC section 3), always on. Modified keys before plain ones.
        let table = [
            (CTRL, Key::F2, Cmd::AlignRuler),
            (CTRL, Key::F3, Cmd::Align(Align::Left)),
            (CTRL, Key::F5, Cmd::Align(Align::Center)),
            (CTRL, Key::F7, Cmd::Align(Align::Right)),
            (CTRL, Key::F4, Cmd::Align(Align::Top)),
            (CTRL, Key::F6, Cmd::Align(Align::Middle)),
            (CTRL, Key::F8, Cmd::Align(Align::Bottom)),
            (CTRL, Key::F9, Cmd::Align(Align::PageCenter)),
            (CTRL, Key::F10, Cmd::Align(Align::PageMiddle)),
            (SHIFT, Key::F5, Cmd::Ungroup),
            (SHIFT, Key::F11, Cmd::Disconnect),
            (NONE, Key::F11, Cmd::Connect),
            (SHIFT, Key::F7, Cmd::FlipV),
            (SHIFT, Key::F9, Cmd::Front),
            (ALT, Key::Backspace, Cmd::Undo),
            (SHIFT, Key::Delete, Cmd::Cut),
            (CTRL, Key::Insert, Cmd::Copy),
            (SHIFT, Key::Insert, Cmd::Paste),
            // The modern clipboard keys work in both schemes (Draw 3's Ctrl+V
            // for View Previous gave way to Paste; Previous View is on the
            // View menu).
            (CMD, Key::X, Cmd::Cut),
            (CMD, Key::C, Cmd::Copy),
            (CMD, Key::V, Cmd::Paste),
            (CMD, Key::D, Cmd::Duplicate),
            (NONE, Key::F2, Cmd::SelectAll),
            (NONE, Key::F5, Cmd::Group),
            (NONE, Key::F7, Cmd::FlipH),
            (NONE, Key::F9, Cmd::Back),
            (NONE, Key::F12, Cmd::Name),
            (NONE, Key::Delete, Cmd::Delete),
        ];
        for (m, k, c) in table {
            if pressed(m, k) {
                self.run(c);
            }
        }
        if pressed(NONE, Key::F3) {
            self.view_action(ViewAction::Redraw);
        }

        // Editing keys.
        if pressed(NONE, Key::Escape) && self.editor.cancel() {
            self.status.clear();
        }
        if pressed(NONE, Key::Enter) {
            let style = self.current.clone();
            let out = self.editor.finish(&mut self.doc, &style);
            if out.changed {
                self.changed();
            }
        }
        if pressed(NONE, Key::Backspace) && !self.editor.remove_last_point() {
            // Backspace deletes too: it is the Delete key on Mac keyboards.
            self.run(Cmd::Delete);
        }
        let step = edit::ruler_step(&self.doc.rulers);
        for (k, dx, dy) in [
            (Key::ArrowLeft, -1.0, 0.0),
            (Key::ArrowRight, 1.0, 0.0),
            (Key::ArrowUp, 0.0, -1.0),
            (Key::ArrowDown, 0.0, 1.0),
        ] {
            for (m, amount) in [(SHIFT, step), (NONE, 1.0)] {
                if pressed(m, k) && self.has_selection() && self.editor.is_idle() {
                    let d = rgdraw_core::kurbo::Vec2::new(dx * amount, dy * amount);
                    self.command(|doc, sel| edit::move_by(doc, sel, d));
                }
            }
        }
    }

    fn enabled(&self, c: Cmd) -> bool {
        let n = self.editor.selection.len();
        let idle = self.editor.is_idle();
        match c {
            Cmd::Undo => idle && self.editor.history.can_undo(),
            Cmd::Redo => idle && self.prefs.undo == UndoMode::MultiLevel && self.editor.history.can_redo(),
            // The system clipboard may hold a picture, which is too slow to
            // check every frame: Paste says so if there is nothing.
            Cmd::Paste => idle,
            Cmd::SelectAll => idle && !self.doc.symbols.is_empty(),
            Cmd::Group => idle && n >= 2,
            Cmd::Ungroup => {
                idle && self.editor.selection.iter().any(|&i| matches!(self.doc.symbols[i].kind, SymbolKind::Group(_)))
            }
            Cmd::Name => idle && n == 1,
            Cmd::ConvertToCurves | Cmd::Justify(_) => idle && !self.text_targets().is_empty(),
            Cmd::FitText => {
                idle && (edit::fit_pair(&self.doc, &self.editor.selection).is_some() || self.fitted_text_selected())
            }
            Cmd::Paragraph => idle && self.text_targets().iter().any(|&i| !self.is_fitted(i)),
            Cmd::Blend => {
                idle && n == 2
                    && self
                        .editor
                        .selection
                        .iter()
                        .all(|&i| rgdraw_core::blend::blendable(&self.doc.symbols[i]).is_ok())
            }
            Cmd::Disconnect => {
                idle && self
                    .editor
                    .selection
                    .iter()
                    .any(|&i| matches!(&self.doc.symbols[i].kind, SymbolKind::Curve(c) if c.connected))
            }
            Cmd::Align(Align::PageCenter | Align::PageMiddle) | Cmd::AlignRuler => idle && n >= 1,
            Cmd::Align(_) => idle && n >= 2,
            _ => idle && n >= 1,
        }
    }

    fn run(&mut self, c: Cmd) {
        if !self.enabled(c) {
            return;
        }
        match c {
            Cmd::Undo => self.undo(),
            Cmd::Redo => self.redo(),
            Cmd::Cut => self.cut(),
            Cmd::Copy => self.copy(),
            Cmd::Paste => self.paste(),
            Cmd::Delete => self.delete(),
            Cmd::Duplicate => self.command(|d, s| *s = edit::duplicate(d, s)),
            Cmd::SelectAll => self.select_all(),
            Cmd::Align(a) => self.command(|d, s| edit::align(d, s, a)),
            Cmd::AlignRuler => self.command(|d, s| edit::align_to_ruler(d, s)),
            Cmd::Group => self.command(|d, s| *s = edit::group(d, s)),
            Cmd::Ungroup => self.command(|d, s| *s = edit::ungroup(d, s)),
            Cmd::Connect => {
                let fill = self.current.fill.clone();
                self.command(|d, s| *s = reshape::connect(d, s, &fill));
            }
            Cmd::Disconnect => self.command(|d, s| *s = reshape::disconnect(d, s)),
            Cmd::Front => self.command(|d, s| *s = edit::to_front(d, s)),
            Cmd::Back => self.command(|d, s| *s = edit::to_back(d, s)),
            Cmd::FlipH => self.command(|d, s| edit::flip(d, s, true)),
            Cmd::FlipV => self.command(|d, s| edit::flip(d, s, false)),
            Cmd::ConvertToCurves => {
                let targets = self.text_targets();
                self.command(|d, _| {
                    for i in targets {
                        if let Some(c) = rgdraw_render::text::to_curve(&d.symbols[i]) {
                            d.symbols[i] = c;
                        }
                    }
                });
            }
            Cmd::FitText => {
                if self.fitted_text_selected() {
                    self.command(|d, s| *s = edit::unfit_text(d, s));
                    self.status = "Text straightened; its curve is back as a separate symbol".into();
                } else {
                    self.command(|d, s| *s = edit::fit_text_to_curve(d, s));
                    self.status = "Text fitted to the curve. Justification moves it along the curve".into();
                }
            }
            Cmd::Blend => self.blend_dialog = Some(BlendDialog { steps: 10, reverse: false }),
            Cmd::Background => {
                let i = self.editor.selection[0];
                self.background_dialog = Some(BackgroundDialog { background: self.doc.symbols[i].style.background });
            }
            Cmd::Paragraph => {
                let t = self.text_targets().into_iter().find_map(|i| match &self.doc.symbols[i].kind {
                    SymbolKind::Text(t) if t.path.is_none() => Some(t.clone()),
                    _ => None,
                });
                if let Some(t) = t {
                    let width =
                        t.wrap_width.unwrap_or_else(|| rgdraw_render::text::layout(&t).bounds.width().max(96.0));
                    self.paragraph_dialog =
                        Some(ParagraphDialog { wrap: t.wrap_width.is_some(), width, spacing: t.line_spacing });
                }
            }
            Cmd::Justify(a) => {
                self.current_align = a;
                let targets = self.text_targets();
                self.command(|d, _| {
                    for i in targets {
                        if let SymbolKind::Text(t) = &mut d.symbols[i].kind {
                            realign(t, a);
                        }
                    }
                });
            }
            Cmd::Name => {
                let i = self.editor.selection[0];
                self.name_dialog = Some(self.doc.symbols[i].name.clone().unwrap_or_default());
            }
        }
    }

    /// A menu item for a command, enabled when the command can run.
    fn item(&mut self, ui: &mut egui::Ui, label: &str, shortcut: &str, c: Cmd) {
        if ui.add_enabled(self.enabled(c), Button::new(label).shortcut_text(shortcut)).clicked() {
            self.run(c);
        }
    }

    // ---- panels ------------------------------------------------------------------

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui
                    .add(
                        Button::new("New").shortcut_text(
                            ui.ctx().format_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::N)),
                        ),
                    )
                    .clicked()
                {
                    self.request(Pending::New);
                }
                if ui
                    .add(
                        Button::new("Open...").shortcut_text(
                            ui.ctx().format_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::O)),
                        ),
                    )
                    .clicked()
                {
                    self.request(Pending::Open(None));
                }
                if ui.add(Button::new("Save").shortcut_text("Ctrl+S")).clicked() {
                    self.save();
                }
                if ui.button("Save As...").clicked() {
                    self.save_as();
                }
                later(ui, "Recall", "", "Phase 8");
                ui.separator();
                if ui.button("Import...").on_hover_text("Place a PNG or JPEG picture in the drawing").clicked() {
                    self.import_dialog();
                }
                if ui.button("Export...").on_hover_text("Save as a PNG picture or a PDF").clicked() {
                    self.export_dialog = Some(self.export_settings);
                }
                ui.separator();
                if ui
                    .add(egui::Button::new("Print...").shortcut_text("Shift+F4"))
                    .on_hover_text("Print the page")
                    .clicked()
                {
                    self.print_request = Some(print::Request::Page);
                }
                if ui
                    .add(egui::Button::new("Print View").shortcut_text("F4"))
                    .on_hover_text("Print what is in the window, as large as fits the paper")
                    .clicked()
                {
                    self.print_request = Some(print::Request::View);
                }
                if ui.button("Printer Setup...").on_hover_text("Choose the printer and its settings").clicked() {
                    self.print_request = Some(print::Request::Setup);
                }
                ui.separator();
                if ui.button("Exit").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Edit", |ui| {
                let modern = self.prefs.shortcuts == Shortcuts::Modern;
                let k = |classic: &'static str, m: &'static str| if modern { m } else { classic };
                self.item(ui, "Undo", k("Alt+Backspace", "Ctrl+Z"), Cmd::Undo);
                if self.prefs.undo == UndoMode::MultiLevel {
                    self.item(ui, "Redo", k("", "Ctrl+Y"), Cmd::Redo);
                }
                ui.separator();
                self.item(ui, "Cut", "Ctrl+X", Cmd::Cut);
                self.item(ui, "Copy", "Ctrl+C", Cmd::Copy);
                self.item(ui, "Paste", "Ctrl+V", Cmd::Paste);
                self.item(ui, "Delete", "Del", Cmd::Delete);
                self.item(ui, "Duplicate", "Ctrl+D", Cmd::Duplicate);
                ui.separator();
                self.item(ui, "Select All", "F2", Cmd::SelectAll);
            });
            ui.menu_button("Change", |ui| {
                ui.menu_button("Align", |ui| {
                    for (n, k, a) in [
                        ("Left", "Ctrl+F3", Align::Left),
                        ("Center", "Ctrl+F5", Align::Center),
                        ("Right", "Ctrl+F7", Align::Right),
                        ("Top", "Ctrl+F4", Align::Top),
                        ("Middle", "Ctrl+F6", Align::Middle),
                        ("Bottom", "Ctrl+F8", Align::Bottom),
                        ("Page Center", "Ctrl+F9", Align::PageCenter),
                        ("Page Middle", "Ctrl+F10", Align::PageMiddle),
                    ] {
                        self.item(ui, n, k, Cmd::Align(a));
                    }
                    self.item(ui, "To Ruler", "Ctrl+F2", Cmd::AlignRuler);
                });
                ui.menu_button("Arrange", |ui| {
                    self.item(ui, "Group", "F5", Cmd::Group);
                    self.item(ui, "Ungroup", "Shift+F5", Cmd::Ungroup);
                    self.item(ui, "Connect", "F11", Cmd::Connect);
                    self.item(ui, "Disconnect", "Shift+F11", Cmd::Disconnect);
                });
                ui.menu_button("Order", |ui| {
                    self.item(ui, "To Front", "Shift+F9", Cmd::Front);
                    self.item(ui, "To Back", "F9", Cmd::Back);
                });
                ui.menu_button("Flip", |ui| {
                    self.item(ui, "Horizontal", "F7", Cmd::FlipH);
                    self.item(ui, "Vertical", "Shift+F7", Cmd::FlipV);
                });
                self.item(ui, "Background...", "", Cmd::Background);
                ui.separator();
                self.item(ui, "Convert to Curves", "", Cmd::ConvertToCurves);
                let fit_label = if self.fitted_text_selected() { "Unfit Text from Curve" } else { "Fit Text to Curve" };
                if ui
                    .add_enabled(self.enabled(Cmd::FitText), Button::new(fit_label))
                    .on_disabled_hover_text("Select one text and one curve (or line, arc, ellipse...)")
                    .clicked()
                {
                    self.run(Cmd::FitText);
                }
                ui.menu_button("Justification", |ui| {
                    self.item(ui, "Left", "", Cmd::Justify(TextAlign::Left));
                    self.item(ui, "Centre", "", Cmd::Justify(TextAlign::Center));
                    self.item(ui, "Right", "", Cmd::Justify(TextAlign::Right));
                });
                self.item(ui, "Paragraph...", "", Cmd::Paragraph);
                ui.separator();
                self.item(ui, "Name...", "F12", Cmd::Name);
                if ui
                    .add_enabled(self.enabled(Cmd::Blend), Button::new("Blend..."))
                    .on_disabled_hover_text("Select exactly two symbols (not text, groups or bitmaps)")
                    .clicked()
                {
                    self.run(Cmd::Blend);
                }
            });
            ui.menu_button("Colors", |ui| {
                let sel = self.palette_sel.is_some();
                if ui
                    .add_enabled(sel, Button::new("Edit Color..."))
                    .on_disabled_hover_text("Click a colour in the palette first")
                    .clicked()
                {
                    self.show_edit_color = true;
                }
                if ui
                    .add_enabled(sel, Button::new("Delete"))
                    .on_disabled_hover_text("Click a colour in the palette first")
                    .clicked()
                {
                    if let Some(i) = self.palette_sel.take() {
                        let p = self.palette_mut();
                        if i < p.len() && p.len() > 1 {
                            p.remove(i);
                        }
                        self.changed();
                    }
                }
                if ui.button("Reset").on_hover_text("Back to the default palette").clicked() {
                    self.doc.palette.clear();
                    self.palette_sel = None;
                    self.changed();
                }
                ui.separator();
                if ui.button("Open Palette...").clicked() {
                    self.open_palette();
                }
                if ui.button("Save Palette...").clicked() {
                    self.save_palette();
                }
            });
            ui.menu_button("Preferences", |ui| {
                ui.menu_button("Handles", |ui| {
                    ui.radio_value(&mut self.prefs.handles, HandleSize::Small, "Small");
                    ui.radio_value(&mut self.prefs.handles, HandleSize::Medium, "Medium");
                    ui.radio_value(&mut self.prefs.handles, HandleSize::Large, "Large");
                });
                ui.checkbox(&mut self.prefs.auto_scroll, "Auto Scroll");
                ui.separator();
                if ui.button("Page...").clicked() {
                    self.page_dialog = Some(PageDialog { page: self.doc.page, units: self.doc.rulers.units });
                }
                if ui.button("Rulers and Grid...").clicked() {
                    self.rulers_dialog = Some(self.doc.rulers);
                }
                ui.separator();
                let mut objects = self.prefs.assist.snap.objects;
                if ui.add(egui::Checkbox::new(&mut objects, "Snap to Objects")).on_hover_text("Alt+Z").changed() {
                    self.toggle_snap_objects();
                }
                if ui.checkbox(&mut self.doc.rulers.snap, "Snap to Grid").changed() {
                    self.changed();
                }
                let mut guides = self.prefs.assist.guides.show;
                if ui.add(egui::Checkbox::new(&mut guides, "Alignment Guides")).on_hover_text("Shift+Alt+A").changed() {
                    self.toggle_guides();
                }
                if ui.button("Snapping and Guides...").clicked() {
                    self.assist_dialog =
                        Some(AssistDialog::new(assist::Page::Snapping, self.prefs.assist, self.doc.rulers.snap));
                }
                ui.separator();
                ui.menu_button("Shortcut keys", |ui| {
                    ui.radio_value(
                        &mut self.prefs.shortcuts,
                        Shortcuts::Classic,
                        "Classic (Ctrl+Z zoom tool, Alt+Backspace undo)",
                    );
                    ui.radio_value(
                        &mut self.prefs.shortcuts,
                        Shortcuts::Modern,
                        "Modern (Ctrl+Z undo, Ctrl+Y redo, Ctrl+A select all)",
                    );
                });
                ui.menu_button("Undo", |ui| {
                    ui.radio_value(
                        &mut self.prefs.undo,
                        UndoMode::Classic,
                        "Classic (last change only; Undo again redoes it)",
                    );
                    ui.radio_value(&mut self.prefs.undo, UndoMode::MultiLevel, "Multi-level, with Redo");
                });
            });
            ui.menu_button("Help", |ui| {
                if ui.button("Contents").clicked() {
                    self.show_help = true;
                }
                if ui.button("Keyboard Shortcuts").clicked() {
                    self.show_keys = true;
                }
                ui.separator();
                if ui.button("About RGDraw").clicked() {
                    self.show_about = true;
                }
            });
        });
    }

    fn toolbox(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing = Vec2::splat(3.0);
        let section = |ui: &mut egui::Ui, title: &str| {
            ui.add_space(4.0);
            ui.label(RichText::new(title).small().weak());
        };
        let tool_grid = |ui: &mut egui::Ui, list: &[Tool], this: &mut Self| {
            for row in list.chunks(2) {
                ui.horizontal(|ui| {
                    for &t in row {
                        let r = icon_button(ui, this.tool == t, true, |p, r, c| tools::paint_tool(p, r, c, t));
                        let r = match t.phase_note() {
                            Some(n) => r.on_hover_text(format!("{}\n{n}", t.name())),
                            None => r.on_hover_text(t.name()),
                        };
                        if r.clicked() {
                            this.set_tool(t);
                        }
                    }
                });
            }
        };
        section(ui, "Pointer");
        tool_grid(ui, POINTER_TOOLS, self);
        section(ui, "Draw");
        tool_grid(ui, DRAW_TOOLS, self);
        section(ui, "Text");
        tool_grid(ui, &[Tool::Text], self);
        section(ui, "View");
        tool_grid(ui, &[Tool::Zoom], self);
        for row in VIEW_ACTIONS.chunks(2) {
            ui.horizontal(|ui| {
                for &a in row {
                    let enabled = a != ViewAction::Previous || self.canvas.has_previous();
                    let r = icon_button(ui, false, enabled, |p, r, c| tools::paint_view_action(p, r, c, a))
                        .on_hover_text(a.name());
                    if r.clicked() && enabled {
                        self.view_action(a);
                    }
                }
            });
        }
    }

    fn color_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            // Current Color-tool settings: three chips select what a palette click sets.
            for (t, label) in
                [(ColorTarget::Fill, "Fill"), (ColorTarget::Line, "Line"), (ColorTarget::Background, "Back")]
            {
                let c = match t {
                    ColorTarget::Fill => fill_color(&self.current.fill),
                    ColorTarget::Line => Some(self.current.line.color),
                    ColorTarget::Background => Some(self.current.background.color),
                };
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(44.0, 34.0), egui::Sense::click());
                let sw = egui::Rect::from_min_size(rect.min + egui::vec2(10.0, 2.0), egui::vec2(24.0, 16.0));
                paint_swatch(ui.painter(), sw, c);
                let sel = self.target == t;
                ui.painter().rect_stroke(
                    sw.expand(if sel { 2.0 } else { 0.0 }),
                    1.0,
                    Stroke::new(
                        if sel { 2.0 } else { 1.0 },
                        if sel { ui.visuals().selection.bg_fill } else { Color32::from_gray(90) },
                    ),
                    egui::StrokeKind::Outside,
                );
                ui.painter().text(
                    rect.center_bottom() - egui::vec2(0.0, 1.0),
                    egui::Align2::CENTER_BOTTOM,
                    label,
                    egui::FontId::proportional(10.0),
                    ui.visuals().text_color(),
                );
                if resp.on_hover_text(format!("Palette clicks set the {} colour", label.to_lowercase())).clicked() {
                    self.target = t;
                }
            }
            ui.separator();
            ui.vertical(|ui| {
                self.style_controls(ui);
                self.text_controls(ui);
            });
            ui.separator();
            // Palette.
            let pal = self.palette();
            let avail = ui.available_width();
            let cell = 15.0;
            let cols = ((avail / cell) as usize).max(8);
            let rows = pal.len().div_ceil(cols).clamp(1, 3);
            let cols = pal.len().div_ceil(rows);
            let (rect, resp) =
                ui.allocate_exact_size(egui::vec2(cols as f32 * cell, rows as f32 * cell), egui::Sense::click());
            for (i, c) in pal.iter().enumerate() {
                let (r, col) = (i / cols, i % cols);
                let sw = egui::Rect::from_min_size(
                    rect.min + egui::vec2(col as f32 * cell, r as f32 * cell),
                    egui::vec2(cell, cell),
                )
                .shrink(1.0);
                paint_swatch(ui.painter(), sw, Some(*c));
                if self.palette_sel == Some(i) {
                    ui.painter().rect_stroke(
                        sw,
                        0.0,
                        Stroke::new(2.0, Color32::from_rgb(255, 140, 0)),
                        egui::StrokeKind::Outside,
                    );
                }
            }
            let hit = |pos: egui::Pos2| {
                let v = pos - rect.min;
                let i = (v.y / cell) as usize * cols + (v.x / cell) as usize;
                (i < pal.len()).then_some(i)
            };
            if let Some(i) = resp.hover_pos().and_then(hit) {
                let c = pal[i];
                resp.clone().on_hover_text(format!("{}  (double-click to edit)", c.to_hex()));
            }
            if resp.double_clicked() {
                if let Some(i) = resp.interact_pointer_pos().and_then(hit) {
                    self.palette_sel = Some(i);
                    self.show_edit_color = true;
                }
            } else if resp.clicked() {
                if let Some(i) = resp.interact_pointer_pos().and_then(hit) {
                    self.palette_sel = Some(i);
                    self.apply_color(pal[i]);
                }
            }
        });
    }

    fn apply_color(&mut self, c: Color) {
        match self.target {
            ColorTarget::Fill => {
                self.current.fill = match &self.current.fill {
                    Fill::None | Fill::Solid(_) => Fill::Solid(c),
                    Fill::Hatch { style, .. } => Fill::Hatch { style: *style, color: c },
                    Fill::Pattern { bits, .. } => Fill::Pattern { bits: *bits, color: c },
                    Fill::Gradient(g) => {
                        let mut g = g.clone();
                        if let Some(s) = g.stops.first_mut() {
                            s.1 = c;
                        }
                        Fill::Gradient(g)
                    }
                }
            }
            ColorTarget::Line => {
                self.current.line.color = c;
                self.current.line.visible = true;
            }
            ColorTarget::Background => self.current.background.color = c,
        }
        let what = match self.target {
            ColorTarget::Fill => "Fill",
            ColorTarget::Line => "Line",
            ColorTarget::Background => "Background",
        };
        self.status = if self.has_selection() {
            format!("{what} colour {} applied to the selection", c.to_hex())
        } else {
            format!("{what} colour for new symbols: {}", c.to_hex())
        };
    }

    /// Text symbols that Text-tool settings apply to: the one being edited, or the
    /// selected ones.
    fn text_targets(&self) -> Vec<usize> {
        if let Some(i) = self.editor.editing_symbol() {
            return vec![i];
        }
        self.editor
            .selection
            .iter()
            .copied()
            .filter(|&i| matches!(self.doc.symbols[i].kind, SymbolKind::Text(_)))
            .collect()
    }

    fn is_fitted(&self, i: usize) -> bool {
        matches!(&self.doc.symbols[i].kind, SymbolKind::Text(t) if t.path.is_some())
    }

    fn fitted_text_selected(&self) -> bool {
        !self.editor.selection.is_empty() && self.editor.selection.iter().all(|&i| self.is_fitted(i))
    }

    fn apply_text_change(&mut self, old: &Font, old_align: TextAlign) {
        let targets = self.text_targets();
        if targets.is_empty() {
            return;
        }
        let (new, align) = (self.current_font.clone(), self.current_align);
        let old = old.clone();
        self.command(|d, _| {
            for i in targets {
                if let SymbolKind::Text(t) = &mut d.symbols[i].kind {
                    let f = &mut t.font;
                    if old.family != new.family {
                        f.family = new.family.clone();
                    }
                    if old.size != new.size {
                        f.size = new.size;
                    }
                    if old.bold != new.bold {
                        f.bold = new.bold;
                    }
                    if old.italic != new.italic {
                        f.italic = new.italic;
                    }
                    if old.underline != new.underline {
                        f.underline = new.underline;
                    }
                    if old_align != align {
                        realign(t, align);
                    }
                }
            }
        });
    }

    fn text_controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let f = &mut self.current_font;
            let shown = rgdraw_render::text::family_list(&f.family).first().cloned().unwrap_or_default();
            egui::ComboBox::from_id_salt("font")
                .width(150.0)
                .height(400.0)
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    for g in ["sans-serif", "serif", "monospace", "cursive", "fantasy"] {
                        ui.selectable_value(&mut f.family, g.to_string(), g);
                    }
                    ui.separator();
                    for fam in rgdraw_render::text::families() {
                        // Quote names with spaces, as CSS font-family lists do.
                        let css = if fam.contains(' ') { format!("'{fam}'") } else { fam.clone() };
                        ui.selectable_value(&mut f.family, css, fam);
                    }
                })
                .response
                .on_hover_text("Font for new text and the selected text");
            let mut pt = f.size * 0.75;
            if ui
                .add(egui::DragValue::new(&mut pt).range(4.0..=500.0).speed(0.25).max_decimals(1).suffix(" pt"))
                .on_hover_text("Font size")
                .changed()
            {
                f.size = pt / 0.75;
            }
            ui.toggle_value(&mut f.bold, RichText::new("B").strong()).on_hover_text("Bold");
            ui.toggle_value(&mut f.italic, RichText::new("I").italics()).on_hover_text("Italic");
            ui.toggle_value(&mut f.underline, RichText::new("U").underline()).on_hover_text("Underline");
            ui.separator();
            for (a, label, tip) in [
                (TextAlign::Left, "Left", "Left justified"),
                (TextAlign::Center, "Centre", "Centred"),
                (TextAlign::Right, "Right", "Right justified"),
            ] {
                ui.selectable_value(&mut self.current_align, a, label).on_hover_text(tip);
            }
        });
    }

    fn style_controls(&mut self, ui: &mut egui::Ui) {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                let fc = fill_color(&self.current.fill).unwrap_or(Color::BLACK);
                let kind = match &self.current.fill {
                    Fill::None => "Unfilled",
                    Fill::Solid(_) => "Solid",
                    Fill::Hatch { .. } => "Hatch",
                    Fill::Pattern { .. } => "Pattern",
                    Fill::Gradient(_) => "Gradient",
                };
                egui::ComboBox::from_id_salt("fill")
                    .width(78.0)
                    .selected_text(kind)
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(kind == "Unfilled", "Unfilled").clicked() {
                            self.current.fill = Fill::None;
                        }
                        if ui.selectable_label(kind == "Solid", "Solid").clicked() {
                            self.current.fill = Fill::Solid(fc);
                        }
                        let mut open = |k: FillKind| {
                            self.fill_editor = Some(FillEditor::new(k, &self.current.fill, self.current.background))
                        };
                        if ui.selectable_label(kind == "Hatch", "Hatch...").clicked() {
                            open(FillKind::Hatch);
                        }
                        if ui.selectable_label(kind == "Pattern", "Bitmap pattern...").clicked() {
                            open(FillKind::Pattern);
                        }
                        if ui.selectable_label(kind == "Gradient", "Gradient...").clicked() {
                            open(FillKind::Gradient);
                        }
                    })
                    .response
                    .on_hover_text("Fill style for new symbols and the selection");
                let editable = match self.current.fill {
                    Fill::Hatch { .. } => Some(FillKind::Hatch),
                    Fill::Pattern { .. } => Some(FillKind::Pattern),
                    Fill::Gradient(_) => Some(FillKind::Gradient),
                    _ => None,
                };
                if let Some(k) = editable {
                    if ui.small_button("Edit...").on_hover_text("Change the hatch, pattern or gradient").clicked() {
                        self.fill_editor = Some(FillEditor::new(k, &self.current.fill, self.current.background));
                    }
                }
                let mut opaque = self.current.background.opaque;
                if ui
                    .checkbox(&mut opaque, "Opaque back")
                    .on_hover_text("Paint the background colour behind hatches and patterns")
                    .changed()
                {
                    self.current.background.opaque = opaque;
                }
            });
            ui.horizontal(|ui| {
                let l = &mut self.current.line;
                let width_text = if !l.visible {
                    "Invisible".to_string()
                } else {
                    match l.width {
                        LineWidth::Hairline => "Hairline".into(),
                        LineWidth::Width(w) => format!("{:.1} pt", w * 0.75),
                    }
                };
                egui::ComboBox::from_id_salt("line")
                    .width(78.0)
                    .selected_text(width_text)
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(!l.visible, "Invisible").clicked() {
                            l.visible = false;
                        }
                        if ui.selectable_label(l.visible && l.width == LineWidth::Hairline, "Hairline").clicked() {
                            l.visible = true;
                            l.width = LineWidth::Hairline;
                        }
                        for pt in [1.0, 2.0, 3.0, 5.0, 8.0] {
                            let w = LineWidth::Width(pt / 0.75);
                            if ui.selectable_label(l.visible && l.width == w, format!("{pt} pt")).clicked() {
                                l.visible = true;
                                l.width = w;
                            }
                        }
                    })
                    .response
                    .on_hover_text("Line width for new symbols (phase 4)");
                let dash = l.dash.keyword().unwrap_or("custom");
                egui::ComboBox::from_id_salt("dash").width(70.0).selected_text(dash.replace('-', " ")).show_ui(
                    ui,
                    |ui| {
                        for d in [Dash::Solid, Dash::Dash, Dash::Dot, Dash::DashDot, Dash::DashDotDot] {
                            let k = d.keyword().unwrap();
                            if ui.selectable_label(l.dash == d, k.replace('-', " ")).clicked() {
                                l.dash = d;
                            }
                        }
                    },
                );
                for (end, salt) in [(&mut l.start, "start"), (&mut l.end, "end")] {
                    egui::ComboBox::from_id_salt(salt)
                        .width(64.0)
                        .selected_text(format!("{salt}: {}", end.keyword()))
                        .show_ui(ui, |ui| {
                            for e in LineEnd::ALL {
                                ui.selectable_value(end, e, e.keyword());
                            }
                        });
                }
            });
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let units = self.doc.rulers.units;
            if let Some(p) = self.canvas.pointer {
                ui.monospace(format!("{:>7} {:>7} {}", fmt_units(p.x, units), fmt_units(p.y, units), units.suffix()));
            } else {
                ui.monospace(format!("{:>7} {:>7} {}", "", "", units.suffix()));
            }
            ui.separator();
            ui.label(format!("{:.0}%", self.canvas.view.zoom * 100.0));
            ui.separator();
            ui.label(self.tool.name().split(" (").next().unwrap_or(""));
            ui.separator();
            let snap = assist::summary(&self.prefs.assist, self.doc.rulers.snap);
            if ui
                .add(egui::Label::new(snap).sense(egui::Sense::click()))
                .on_hover_text("Click for Snapping and Guides")
                .clicked()
            {
                self.assist_dialog =
                    Some(AssistDialog::new(assist::Page::Snapping, self.prefs.assist, self.doc.rulers.snap));
            }
            ui.separator();
            ui.label(format!("{} symbols", self.doc.symbol_count()));
            match self.editor.selection.as_slice() {
                [] => {}
                [i] => {
                    let s = &self.doc.symbols[*i];
                    let kind = s.kind.kind_name();
                    match &s.name {
                        Some(n) => ui.label(format!("· {kind} \"{n}\" selected")),
                        None => ui.label(format!("· {kind} selected")),
                    };
                }
                many => {
                    ui.label(format!("· {} selected", many.len()));
                }
            }
            if !self.warnings.is_empty() && ui.link(format!("{} import notes", self.warnings.len())).clicked() {
                self.show_warnings = true;
            }
            ui.separator();
            ui.label(&self.status);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak(format!("render {:.1} ms", self.canvas.render_ms));
            });
        });
    }

    // ---- dialogs -----------------------------------------------------------------

    fn dialogs(&mut self, ctx: &egui::Context) {
        if let Some(p) = &self.pending {
            let what = match p {
                Pending::New => "starting a new drawing",
                Pending::Open(_) => "opening another drawing",
                Pending::Exit => "exiting",
            };
            let name = self.file_name();
            let mut choice = None;
            egui::Modal::new(egui::Id::unique("save-changes")).show(ctx, |ui| {
                ui.set_width(340.0);
                ui.heading("Save changes?");
                ui.label(format!("Save changes to {name} before {what}?"));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        choice = Some(0);
                    }
                    if ui.button("Don't Save").clicked() {
                        choice = Some(1);
                    }
                    if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        choice = Some(2);
                    }
                });
            });
            match choice {
                Some(0) => {
                    if self.save() {
                        let p = self.pending.take().unwrap();
                        self.perform(p);
                    }
                }
                Some(1) => {
                    let p = self.pending.take().unwrap();
                    self.dirty = false;
                    self.perform(p);
                }
                Some(2) => self.pending = None,
                _ => {}
            }
        }

        if let Some(msg) = self.error.clone() {
            egui::Modal::new(egui::Id::unique("error")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.heading("RGDraw");
                ui.label(msg);
                if ui.button("OK").clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                    self.error = None;
                }
            });
        }

        self.page_dialog(ctx);
        self.name_dialog(ctx);
        self.paragraph_dialog(ctx);
        self.fill_dialogs(ctx);
        self.export_ui(ctx);
        self.rulers_dialog(ctx);
        self.assist_dialog(ctx);

        if self.show_edit_color {
            let mut open = true;
            let pal_len = self.palette().len();
            dialog(ctx, "Edit Color").open(&mut open).resizable(false).show(ctx, |ui| {
                match self.palette_sel.filter(|i| *i < pal_len) {
                    Some(i) => {
                        let c = self.palette()[i];
                        let mut e = Color32::from_rgb(c.r, c.g, c.b);
                        if egui::color_picker::color_picker_color32(ui, &mut e, egui::color_picker::Alpha::Opaque) {
                            self.palette_mut()[i] = Color::rgb(e.r(), e.g(), e.b());
                            self.changed();
                        }
                        ui.label(format!("Palette entry {}: {}", i + 1, self.palette()[i].to_hex()));
                    }
                    None => {
                        ui.label("Click a colour in the palette first.");
                    }
                }
            });
            self.show_edit_color = open;
        }

        dialog(ctx, "About RGDraw").open(&mut self.show_about).resizable(false).show(ctx, |ui| {
            ui.heading(format!("RGDraw {}", env!("CARGO_PKG_VERSION")));
            ui.label("A free drawing program modelled on Micrografx Windows Draw 3.0, for Windows, macOS and Linux.");
            ui.label("Native file format: SVG.");
            ui.hyperlink_to("github.com/Rghezzi69/RGDraw", "https://github.com/Rghezzi69/RGDraw");
            ui.add_space(6.0);
            ui.label(RichText::new("Clean-room implementation from a behavioural spec. No Micrografx code, clip art, fonts, icons or help text are included.").small());
        });

        dialog(ctx, "Keyboard Shortcuts").open(&mut self.show_keys).show(ctx, |ui| {
            egui::Grid::new("keys").striped(true).show(ui, |ui| {
                for (c, k, phase) in KEYS {
                    ui.label(*c);
                    ui.monospace(*k);
                    ui.weak(*phase);
                    ui.end_row();
                }
            });
        });

        dialog(ctx, "RGDraw Help").open(&mut self.show_help).default_width(460.0).show(ctx, |ui| {
            ui.label(HELP);
        });

        if !self.warnings.is_empty() {
            let warnings = &self.warnings;
            dialog(ctx, "Notes from opening this file").open(&mut self.show_warnings).default_width(420.0).show(ctx, |ui| {
                ui.label("Parts of this SVG use features rgdraw doesn't support yet. They were approximated or left out:");
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    for w in warnings {
                        ui.label(format!("• {w}"));
                    }
                });
            });
        }
    }

    fn page_dialog(&mut self, ctx: &egui::Context) {
        let Some(dlg) = &mut self.page_dialog else { return };
        let mut close = false;
        let mut apply = false;
        dialog(ctx, "Page").resizable(false).show(ctx, |ui| {
            let k = dlg.units.px_per_unit();
            let suffix = dlg.units.suffix();
            let pw = dlg.page.width.min(dlg.page.height);
            let ph = dlg.page.width.max(dlg.page.height);
            let current = PAGE_SIZES
                .iter()
                .find(|(_, w, h)| (w - pw).abs() < 0.5 && (h - ph).abs() < 0.5)
                .map(|p| p.0)
                .unwrap_or("Custom");
            egui::Grid::new("page").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label("Size");
                egui::ComboBox::from_id_salt("size").selected_text(current).show_ui(ui, |ui| {
                    for (name, w, h) in PAGE_SIZES {
                        if ui.selectable_label(current == *name, *name).clicked() {
                            let o = dlg.page.orientation();
                            dlg.page.width = *w;
                            dlg.page.height = *h;
                            dlg.page.set_orientation(o);
                        }
                    }
                });
                ui.end_row();
                ui.label("Width");
                let mut w = dlg.page.width / k;
                if ui
                    .add(
                        egui::DragValue::new(&mut w)
                            .speed(0.05)
                            .range(0.5..=200.0)
                            .max_decimals(2)
                            .suffix(format!(" {suffix}")),
                    )
                    .changed()
                {
                    dlg.page.width = w * k;
                }
                ui.end_row();
                ui.label("Height");
                let mut h = dlg.page.height / k;
                if ui
                    .add(
                        egui::DragValue::new(&mut h)
                            .speed(0.05)
                            .range(0.5..=200.0)
                            .max_decimals(2)
                            .suffix(format!(" {suffix}")),
                    )
                    .changed()
                {
                    dlg.page.height = h * k;
                }
                ui.end_row();
                ui.label("Orientation");
                ui.horizontal(|ui| {
                    let mut o = dlg.page.orientation();
                    ui.radio_value(&mut o, Orientation::Portrait, "Portrait");
                    ui.radio_value(&mut o, Orientation::Landscape, "Landscape");
                    dlg.page.set_orientation(o);
                });
                ui.end_row();
                ui.label("Margins");
                ui.horizontal(|ui| {
                    let m = &mut dlg.page.margins;
                    for (label, v) in [("T", &mut m.top), ("R", &mut m.right), ("B", &mut m.bottom), ("L", &mut m.left)]
                    {
                        let mut x = *v / k;
                        ui.label(label);
                        if ui.add(egui::DragValue::new(&mut x).speed(0.01).range(0.0..=20.0).max_decimals(2)).changed()
                        {
                            *v = x * k;
                        }
                    }
                });
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut dlg.page.reduce_to_fit, "Reduce to fit when printing");
                ui.end_row();
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    apply = true;
                    close = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        if apply {
            self.doc.page = dlg.page;
            self.changed();
            self.canvas.fit_pending = true;
        }
        if close {
            self.page_dialog = None;
        }
    }

    fn name_dialog(&mut self, ctx: &egui::Context) {
        let Some(name) = &mut self.name_dialog else { return };
        let mut close = false;
        let mut apply = false;
        dialog(ctx, "Name").resizable(false).show(ctx, |ui| {
            ui.label("Symbol name:");
            let r = ui.add(egui::TextEdit::singleline(name).desired_width(240.0));
            if !r.has_focus() && !r.lost_focus() {
                r.request_focus();
            }
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                apply = true;
                close = true;
            }
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    apply = true;
                    close = true;
                }
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    close = true;
                }
            });
        });
        if apply {
            let n = name.trim().to_string();
            self.command(|d, sel| {
                if let Some(&i) = sel.first() {
                    d.symbols[i].name = (!n.is_empty()).then_some(n);
                }
            });
        }
        if close {
            self.name_dialog = None;
        }
    }

    fn fill_dialogs(&mut self, ctx: &egui::Context) {
        if let Some(ed) = &mut self.fill_editor {
            match ed.show(ctx) {
                fills::Outcome::Open => {}
                fills::Outcome::Cancel => self.fill_editor = None,
                fills::Outcome::Ok => {
                    let (fill, bg) = (ed.fill.clone(), ed.background);
                    self.fill_editor = None;
                    self.current.fill = fill.clone();
                    self.current.background = bg;
                    if self.has_selection() {
                        self.command(|d, sel| {
                            edit::restyle(d, sel, &|st| {
                                st.fill = fill.clone();
                                st.background = bg;
                            })
                        });
                    }
                }
            }
        }
        if let Some(d) = &mut self.blend_dialog {
            match fills::blend_ui(ctx, d) {
                fills::Outcome::Open => {}
                fills::Outcome::Cancel => self.blend_dialog = None,
                fills::Outcome::Ok => {
                    let (steps, reverse) = (d.steps, d.reverse);
                    self.blend_dialog = None;
                    let mut trial = self.doc.clone();
                    match rgdraw_core::blend::blend(&mut trial, &self.editor.selection, steps, reverse) {
                        Ok(_) => {
                            self.command(|doc, s| {
                                if let Ok(new) = rgdraw_core::blend::blend(doc, s, steps, reverse) {
                                    *s = new;
                                }
                            });
                            self.status = format!("Blended in {steps} steps (Ungroup to work on the steps separately)");
                        }
                        Err(e) => self.status = format!("Can't blend: {e}"),
                    }
                }
            }
        }
        if let Some(d) = &mut self.background_dialog {
            match fills::background_ui(ctx, d) {
                fills::Outcome::Open => {}
                fills::Outcome::Cancel => self.background_dialog = None,
                fills::Outcome::Ok => {
                    let bg = d.background;
                    self.background_dialog = None;
                    self.current.background = bg;
                    self.command(|doc, sel| edit::restyle(doc, sel, &|st| st.background = bg));
                }
            }
        }
    }

    fn paragraph_dialog(&mut self, ctx: &egui::Context) {
        let Some(d) = &mut self.paragraph_dialog else { return };
        let units = self.doc.rulers.units;
        let k = units.px_per_unit();
        let mut close = false;
        let mut apply = false;
        dialog(ctx, "Paragraph").resizable(false).show(ctx, |ui| {
            ui.checkbox(&mut d.wrap, "Wrap lines within a paragraph width");
            ui.add_enabled_ui(d.wrap, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Width");
                    let mut w = d.width / k;
                    if ui
                        .add(egui::DragValue::new(&mut w).speed(0.02).range(0.1..=100.0).max_decimals(2).suffix(format!(" {}", units.suffix())))
                        .changed()
                    {
                        d.width = w * k;
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.label("Line spacing");
                ui.add(egui::DragValue::new(&mut d.spacing).speed(0.01).range(0.5..=5.0).max_decimals(2).suffix(" × size"));
            });
            ui.label(RichText::new("Left-justified text wraps to the right of its anchor, centred text around it, right-justified text to its left.").small().weak());
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    apply = true;
                    close = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        if apply {
            let (wrap, spacing) = (d.wrap.then_some(d.width), d.spacing);
            let targets = self.text_targets();
            self.command(|doc, _| {
                for i in targets {
                    if let SymbolKind::Text(t) = &mut doc.symbols[i].kind {
                        if t.path.is_none() {
                            t.wrap_width = wrap;
                            t.line_spacing = spacing;
                        }
                    }
                }
            });
        }
        if close {
            self.paragraph_dialog = None;
        }
    }

    fn rulers_dialog(&mut self, ctx: &egui::Context) {
        let Some(r) = &mut self.rulers_dialog else { return };
        let mut close = false;
        let mut apply = false;
        dialog(ctx, "Rulers and Grid").resizable(false).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Units");
                let before = r.units;
                ui.radio_value(&mut r.units, Units::Centimetres, "Centimetres");
                ui.radio_value(&mut r.units, Units::Inches, "Inches");
                if r.units != before {
                    r.divisions = if r.units == Units::Inches { 8 } else { 10 };
                    r.grid_spacing = r.units.default_grid();
                }
            });
            ui.horizontal(|ui| {
                ui.label("Divisions per unit");
                ui.add(egui::DragValue::new(&mut r.divisions).range(1..=64));
            });
            ui.checkbox(&mut r.visible, "Show rulers");
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Grid spacing");
                let (k, suffix, speed) = match r.units {
                    Units::Centimetres => (PX_PER_CM / 10.0, " mm", 0.1),
                    Units::Inches => (PX_PER_INCH, " in", 0.005),
                };
                let mut shown = r.grid_spacing / k;
                let max = if r.units == Units::Centimetres { 100.0 } else { 4.0 };
                let min = if r.units == Units::Centimetres { 0.1 } else { 0.01 };
                if ui
                    .add(egui::DragValue::new(&mut shown).range(min..=max).speed(speed).max_decimals(3).suffix(suffix))
                    .changed()
                {
                    r.grid_spacing = shown * k;
                }
            });
            ui.checkbox(&mut r.grid, "Show grid");
            ui.checkbox(&mut r.snap, "Snap to grid").on_hover_text(
                "Drawing, moving and resizing land on grid points. Points on objects, the page and alignment guides win over the grid (Preferences > Snapping and Guides).",
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    apply = true;
                    close = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        if apply {
            self.doc.rulers = *r;
            self.changed();
        }
        if close {
            self.rulers_dialog = None;
        }
    }
}

impl eframe::App for DrawApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        // Window close: ask about unsaved changes first.
        if ctx.input(|i| i.viewport().close_requested()) && self.dirty && !self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.pending.is_none() {
                self.pending = Some(Pending::Exit);
            }
        }
        // Files dropped on the window.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect()
        });
        if let Some(p) = dropped.into_iter().next() {
            let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            if matches!(ext.as_str(), "png" | "jpg" | "jpeg") {
                self.import_file(&p);
            } else {
                self.request(Pending::Open(Some(p)));
            }
        }

        self.editor.history.mode = self.prefs.undo;
        if self.editor.is_editing_text() && self.paragraph_dialog.is_none() {
            let out = self.editor.text_input(&ctx, &mut self.doc);
            if out.changed {
                self.changed();
            }
        } else if self.pending.is_none()
            && self.error.is_none()
            && self.name_dialog.is_none()
            && self.paragraph_dialog.is_none()
            && self.fill_editor.is_none()
            && self.blend_dialog.is_none()
            && self.background_dialog.is_none()
            && self.export_dialog.is_none()
            && self.assist_dialog.is_none()
            && !self.printing.is_open()
        {
            self.shortcuts(&ctx);
        }

        let title = format!("{}{} - RGDraw", self.file_name(), if self.dirty { " *" } else { "" });
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }

        // The text controls show the font of the text being edited or selected.
        let focus = self.editor.editing_symbol().or(match self.editor.selection.as_slice() {
            [i] if matches!(self.doc.symbols.get(*i).map(|s| &s.kind), Some(SymbolKind::Text(_))) => Some(*i),
            _ => None,
        });
        if focus != self.shown_text {
            if let Some(SymbolKind::Text(t)) = focus.and_then(|i| self.doc.symbols.get(i)).map(|s| &s.kind) {
                self.current_font = t.font.clone();
                self.current_align = t.align;
            }
            self.shown_text = focus;
        }

        egui::Panel::top("menu").show(ui, |ui| self.menu_bar(ui));
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        egui::Panel::bottom("colors").show(ui, |ui| {
            ui.add_space(2.0);
            let before = self.current.clone();
            let (font_before, align_before) = (self.current_font.clone(), self.current_align);
            self.color_bar(ui);
            if self.current != before && self.has_selection() {
                // Draw applies Color tool changes to the selected symbols.
                let (old, new) = (before, self.current.clone());
                self.command(|d, sel| edit::restyle(d, sel, &|st| apply_style_diff(&old, &new, st)));
            }
            if self.current_font != font_before || self.current_align != align_before {
                self.apply_text_change(&font_before, align_before);
            }
            ui.add_space(2.0);
        });
        egui::Panel::left("toolbox").resizable(false).exact_size(76.0).show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| self.toolbox(ui));
        });
        egui::CentralPanel::no_frame().show(ui, |ui| {
            let base = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf);
            let frame = self.canvas.show(ui, &self.doc, self.revision, self.tool, base.as_deref());
            if let Some(resp) = frame.response {
                self.editor.assist = self.prefs.assist;
                self.editor.revision = self.revision;
                let out = self.editor.interact(
                    ui,
                    &resp,
                    &mut self.canvas,
                    &mut self.doc,
                    self.tool,
                    &self.current,
                    &self.current_font,
                    self.current_align,
                    self.prefs.handle_px(),
                    self.prefs.auto_scroll,
                );
                if out.changed {
                    self.changed();
                    ui.ctx().request_repaint();
                }
                if let Some(st) = out.status {
                    self.status = st;
                }
                // The editor has already started what the new tool does.
                if let Some(t) = out.tool {
                    self.tool = t;
                }
            }
            let painter = ui.painter_at(self.canvas.rect());
            self.editor.paint(&painter, &self.canvas, &self.doc, self.tool, self.prefs.handle_px());
        });

        self.dialogs(&ctx);

        if let Some(req) = self.print_request.take() {
            let job = self.print_job(req);
            let outcome = self.printing.start(frame, req == print::Request::Setup, job);
            self.print_outcome(outcome);
        }
        let outcome = self.printing.ui(&ctx);
        self.print_outcome(outcome);

        if self.prefs != self.saved_prefs {
            if let Err(e) = self.prefs.save() {
                self.status = format!("Couldn't save preferences: {e}");
            }
            self.saved_prefs = self.prefs;
        }

        // Set by "Don't Save"/"Save" in the exit prompt; close in this same frame.
        if self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// A dialog window that opens centred on the main window.
pub(crate) fn dialog(ctx: &egui::Context, title: &str) -> egui::Window<'static> {
    egui::Window::new(title.to_owned())
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .collapsible(false)
}

/// A menu item that exists in Draw 3 but isn't implemented yet.
fn later(ui: &mut egui::Ui, label: &str, shortcut: &str, note: &str) {
    ui.add_enabled(false, Button::new(label).shortcut_text(shortcut)).on_disabled_hover_text(note);
}

/// Change justification keeping the text where it is: the anchor moves to the
/// matching edge (or centre) of the text's box.
fn realign(t: &mut Text, a: TextAlign) {
    let b = rgdraw_render::text::layout(t).bounds;
    t.origin.x = match a {
        TextAlign::Left => b.x0,
        TextAlign::Center => b.center().x,
        TextAlign::Right => b.x1,
    };
    t.align = a;
}

/// Copy the Color-tool settings that changed from `old` to `new` onto `st`.
fn apply_style_diff(old: &Style, new: &Style, st: &mut Style) {
    if old.fill != new.fill {
        st.fill = new.fill.clone();
    }
    if old.background != new.background {
        st.background = new.background;
    }
    let (o, n, l) = (&old.line, &new.line, &mut st.line);
    if o.visible != n.visible {
        l.visible = n.visible;
    }
    if o.color != n.color {
        l.color = n.color;
    }
    if o.width != n.width {
        l.width = n.width;
    }
    if o.dash != n.dash {
        l.dash = n.dash.clone();
    }
    if o.start != n.start {
        l.start = n.start;
    }
    if o.end != n.end {
        l.end = n.end;
    }
}

fn fill_color(f: &Fill) -> Option<Color> {
    match f {
        Fill::None => None,
        Fill::Solid(c) => Some(*c),
        Fill::Hatch { color, .. } | Fill::Pattern { color, .. } => Some(*color),
        Fill::Gradient(g) => g.stops.first().map(|s| s.1),
    }
}

/// A colour swatch; `None` draws the "no colour" diagonal.
fn paint_swatch(p: &egui::Painter, r: egui::Rect, c: Option<Color>) {
    match c {
        Some(c) => {
            if !c.is_opaque() {
                // Checkerboard behind translucent colours.
                p.rect_filled(r, 0.0, Color32::WHITE);
                let h = r.height() / 2.0;
                p.rect_filled(
                    egui::Rect::from_min_size(r.min, egui::vec2(r.width() / 2.0, h)),
                    0.0,
                    Color32::LIGHT_GRAY,
                );
                p.rect_filled(
                    egui::Rect::from_min_size(r.center(), egui::vec2(r.width() / 2.0, h)),
                    0.0,
                    Color32::LIGHT_GRAY,
                );
            }
            p.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a));
            p.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::from_black_alpha(60)), egui::StrokeKind::Inside);
        }
        None => {
            p.rect_filled(r, 0.0, Color32::WHITE);
            p.line_segment([r.left_bottom(), r.right_top()], Stroke::new(1.5, Color32::RED));
        }
    }
}

const KEYS: &[(&str, &str, &str)] = &[
    ("New / Open / Save", "Ctrl+N / Ctrl+O / Ctrl+S", ""),
    ("Save As", "Ctrl+Shift+S", ""),
    ("Redraw", "F3", ""),
    ("Zoom tool", "Ctrl+Z", "classic keys"),
    ("Undo / Redo", "Ctrl+Z / Ctrl+Y", "modern keys"),
    ("Cut / Copy / Paste (also pastes a copied picture)", "Ctrl+X / Ctrl+C / Ctrl+V", ""),
    ("Select All", "Ctrl+A", "modern keys"),
    ("Zoom in / out", "Ctrl+= / Ctrl+-", ""),
    ("Pan", "Wheel, middle drag, Space+drag", ""),
    ("Zoom at pointer", "Ctrl+wheel, pinch", ""),
    ("Select All", "F2", ""),
    ("Undo", "Alt+Backspace", ""),
    ("Cut / Copy / Paste", "Shift+Del / Ctrl+Ins / Shift+Ins", ""),
    ("Delete", "Del (or Backspace)", ""),
    ("Duplicate", "Ctrl+D", ""),
    ("Move selection", "Arrows (1 px), Shift+Arrows (1 ruler division)", ""),
    ("Cancel / deselect", "Esc", ""),
    ("Finish polyline or curve", "Enter or double-click", ""),
    ("Group / Ungroup", "F5 / Shift+F5", ""),
    ("Flip horizontally / vertically", "F7 / Shift+F7", ""),
    ("Move to back / front", "F9 / Shift+F9", ""),
    ("Name", "F12", ""),
    ("Align to Ruler", "Ctrl+F2", ""),
    ("Align Left / Center / Right", "Ctrl+F3 / F5 / F7", ""),
    ("Align Top / Middle / Bottom", "Ctrl+F4 / F6 / F8", ""),
    ("Align Page Center / Middle", "Ctrl+F9 / F10", ""),
    ("Connect / Disconnect", "F11 / Shift+F11", ""),
    ("Reshape: delete / duplicate picked point", "Del / Ins", ""),
    ("Snap to Objects on / off", "Alt+Z", ""),
    ("Alignment Guides on / off", "Shift+Alt+A", ""),
    ("Print View / Print Page", "F4 / Shift+F4", ""),
];

const HELP: &str = "RGDraw works like Micrografx Windows Draw 3.0, with a few modern additions (snapping, alignment guides, text selection, PNG and PDF export). Drawings are saved as SVG files.

Drawing
• Pick a Draw tool. Line, Rectangle, Rounded rectangle and Ellipse: drag. Hold Ctrl for squares, circles and 45° lines; Ctrl also keeps each Polyline segment to 45° steps.
• Polyline and Curve: click each point; double-click or press Enter to finish; click the first point to close the shape; Backspace removes the last point; Esc cancels.
• Pie and Arc: drag out the ellipse, then click where the edge starts and where it ends (clockwise).
• Freehand: drag.
• New symbols use the fill, line and background settings in the colour bar. With symbols selected, changing those settings changes the selection.

Selecting and arranging
• Select tool: click a symbol; Shift+click adds or removes; drag a box around symbols; F2 selects all. Unfilled shapes are picked by their outline.
• Drag to move, drag a handle to resize (Ctrl on a corner keeps proportions), arrow keys nudge.
• Edit: Undo, Cut, Copy, Paste, Delete, Duplicate. Change: Align, Group/Ungroup, Order, Flip, Name.
• Cut, Copy and Paste: Ctrl+X, Ctrl+C, Ctrl+V (or Draw 3's Shift+Del, Ctrl+Ins, Shift+Ins). Paste also takes a picture copied in another program (a screenshot, a picture from a web page or Paint) and puts it in the middle of the window; whatever was copied last is pasted.
• Snapping and alignment guides (additions after TraceDraw, Preferences > Snapping and Guides): Snap to Objects (Alt+Z) catches nodes, intersections, midpoints, quadrants, tangents, perpendiculars, edges, centres and text baselines; Snap to page catches its corners, edge midpoints, centre and margins; Snap to Grid uses the grid spacing in Preferences > Rulers and Grid. Alignment guides (Shift+Alt+A) line up edges and centres with other symbols and the page, and match gaps and sizes, while you move, draw and resize. The status bar shows what is on; click it for the settings.
• Rotate and Slant tools: click a symbol, then drag (Ctrl for 15° steps). Rotation is about the centre; Slant leans sideways or up and down depending on which way you first drag.
• Reshape Points: drag a point; click the outline to add a point; right-click a point to delete, duplicate or cut the symbol there (Del and Ins work on the picked point). Rounded rectangles have a corner handle; pies and arcs have handles for their two angles.
• Reshape Bezier: as above, plus the control handles of curve points. Round points keep their handles in line; Ctrl+drag a handle for a sharp corner.
• Smooth / Unsmooth: click a point to round it or make it sharp, or click the outline to do every point.
• Connect (F11) joins the selected open symbols end to nearest end, closes the result and fills it with the current fill; selected closed symbols become holes in it. Disconnect (Shift+F11) splits it again.
• Text: click to type; drag a box to get text that wraps at the box width. Change > Paragraph sets the wrap width and line spacing. Select a text and a curve (or line, arc, ellipse...) and choose Change > Fit Text to Curve to run the text along it; Justification then moves it to the start, middle or end. Choose the menu item again (Unfit) to straighten it.
• Fills: in the colour bar, choose Hatch..., Bitmap pattern... or Gradient... to open its editor (Edit... reopens it). Change > Background sets the colour behind hatches and patterns, and whether it is opaque.
• Change > Blend: select two symbols to make 1 to 100 in-between steps that morph the outline and colours. Reverse Points fixes blends that twist. The result is a group; Ungroup to edit the steps.
• File > Import places a PNG or JPEG picture in the middle of the page (also: drop the file on the window). Pictures are stored inside the drawing, so the SVG file is self-contained.
• File > Export saves a PNG picture (whole page, the drawing only, or the selection; any resolution; white or transparent background) or a PDF of the page (vector, fonts embedded).
• Undo follows Draw 3: only the last change, and Undo again redoes it. Preferences > Undo switches to multi-level undo with Redo.

Viewing
• Zoom tool (click, Shift+click, drag an area), Actual Size, View Page, Previous View, Redraw. Wheel scrolls, Ctrl+wheel zooms, middle button or Space+drag pans.

Printing
• File > Print (Shift+F4) prints the page: actual size, or shrunk to fit if Preferences > Page > Reduce to Fit is on. Print View (F4) prints what is in the window, as large as fits the paper. Printer Setup chooses the printer; on Windows these are the system dialogs, and the paper size and orientation start out matching the drawing's page.

Editing text
• With the Text tool, click in text to place the caret, drag across it (or Shift+click) to select, double-click to select a word, triple-click to select all of it. Double-clicking text with the Select tool edits it with that word selected (a third click selects all). Shift+arrows, Home and End extend the selection; Ctrl+arrows move by word; Ctrl+A selects all; typing replaces the selection; Ctrl+C / X / V (or Ctrl+Ins, Shift+Del, Shift+Ins) copy, cut and paste text with other programs.";
