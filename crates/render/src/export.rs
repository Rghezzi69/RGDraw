//! File > Export: PNG (rendered with our renderer, exactly as on screen) and PDF
//! (vector: our SVG output converted by svg2pdf, with fonts embedded).

use crate::{render, text, RenderOptions};
use rgdraw_core::kurbo::{Affine, Rect};
use rgdraw_core::{svg, Document};
use std::path::Path;
use std::sync::{Arc, OnceLock};

/// Largest PNG we will make, in pixels per side.
pub const MAX_PNG_SIDE: u32 = 20_000;

/// Pixel size of a PNG of `area` (page px) at `dpi`.
pub fn png_size(area: Rect, dpi: f64) -> (u32, u32) {
    let k = dpi / 96.0;
    ((area.width() * k).ceil().max(1.0) as u32, (area.height() * k).ceil().max(1.0) as u32)
}

/// Render `area` (page coordinates) to PNG at `dpi`. `transparent` leaves the
/// background clear instead of white.
pub fn png(
    doc: &Document,
    area: Rect,
    dpi: f64,
    transparent: bool,
    base_dir: Option<&Path>,
) -> Result<Vec<u8>, String> {
    let (w, h) = png_size(area, dpi);
    if w > MAX_PNG_SIDE || h > MAX_PNG_SIDE {
        return Err(format!("{w} x {h} pixels is too large; lower the resolution"));
    }
    let mut pm = tiny_skia::Pixmap::new(w, h).ok_or("not enough memory for an image that size")?;
    if !transparent {
        pm.fill(tiny_skia::Color::WHITE);
    }
    let k = dpi / 96.0;
    let view = Affine::scale(k) * Affine::translate((-area.x0, -area.y0));
    let opts = RenderOptions { base_dir: base_dir.map(Path::to_path_buf) };
    render(doc, &mut pm.as_mut(), view, &opts);
    pm.encode_png().map_err(|e| e.to_string())
}

/// Fonts for the PDF converter (svg2pdf brings its own copy of the font library).
fn pdf_fonts() -> Arc<usvg::fontdb::Database> {
    static DB: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        db.load_font_data(epaint_default_fonts::UBUNTU_LIGHT.to_vec());
        // Same generic-family choices as the screen text engine.
        let installed = text::families();
        let pick = |cands: &[&str]| {
            cands.iter().find(|c| installed.iter().any(|f| f.eq_ignore_ascii_case(c))).map(|c| c.to_string())
        };
        if let Some(f) =
            pick(&["Arial", "Helvetica", "Liberation Sans", "DejaVu Sans", "Noto Sans", "Segoe UI", "Ubuntu"])
        {
            db.set_sans_serif_family(f);
        }
        if let Some(f) = pick(&["Times New Roman", "Times", "Liberation Serif", "DejaVu Serif", "Noto Serif"]) {
            db.set_serif_family(f);
        }
        if let Some(f) = pick(&[
            "Courier New",
            "Courier",
            "Liberation Mono",
            "DejaVu Sans Mono",
            "Noto Sans Mono",
            "Consolas",
            "Menlo",
        ]) {
            db.set_monospace_family(f);
        }
        Arc::new(db)
    })
    .clone()
}

/// The whole page as a vector PDF.
pub fn pdf(doc: &Document, base_dir: Option<&Path>) -> Result<Vec<u8>, String> {
    // Make sure wrapped text is written as it appears on screen.
    text::install();
    // Page size in points with svg2pdf's default 72 dpi: at other dpi settings
    // svg2pdf 0.13 mis-scales gradients (they stop short or go flat).
    let svg_text = svg::write_svg_points(doc);
    let opts =
        usvg::Options { fontdb: pdf_fonts(), resources_dir: base_dir.map(Path::to_path_buf), ..Default::default() };
    let tree = usvg::Tree::from_str(&svg_text, &opts).map_err(|e| format!("couldn't prepare the drawing: {e}"))?;
    let page = svg2pdf::PageOptions { dpi: 72.0 };
    svg2pdf::to_pdf(&tree, svg2pdf::ConversionOptions::default(), page)
        .map_err(|e| format!("PDF conversion failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rgdraw_core::kurbo::Point;
    use rgdraw_core::model::*;
    use rgdraw_core::Color;

    fn doc() -> Document {
        let mut d = Document::new();
        let mut s = Symbol::new(SymbolKind::Rect { rect: Rect::new(96.0, 96.0, 192.0, 144.0), rx: 0.0, ry: 0.0 });
        s.style.fill = Fill::Gradient(Gradient::linear(0.0, Color::rgb(255, 0, 0), Color::rgb(0, 0, 255)));
        d.symbols.push(s);
        let mut t = Symbol::new(SymbolKind::Text(Text::new(Point::new(96.0, 200.0), "PDF text")));
        t.style.fill = Fill::Solid(Color::BLACK);
        d.symbols.push(t);
        d
    }

    #[test]
    fn png_area_and_dpi() {
        let d = doc();
        let area = Rect::new(96.0, 96.0, 192.0, 144.0);
        assert_eq!(png_size(area, 300.0), (300, 150));
        let bytes = png(&d, area, 300.0, true, None).unwrap();
        let pm = tiny_skia::Pixmap::decode_png(&bytes).unwrap();
        assert_eq!((pm.width(), pm.height()), (300, 150));
        // Left edge red, right edge blue: the gradient fills the exported area.
        let l = pm.pixel(3, 75).unwrap().demultiply();
        let r = pm.pixel(296, 75).unwrap().demultiply();
        assert!(l.red() > 200 && l.blue() < 60 && r.blue() > 200 && r.red() < 60);
        assert!(png(&d, area, 1_000_000.0, false, None).is_err());
    }

    #[test]
    fn pdf_is_a4_sized_vector() {
        let bytes = pdf(&doc(), None).unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
        let s = String::from_utf8_lossy(&bytes);
        // A4 = 595.276 x 841.89 pt.
        assert!(s.contains("595.27") && s.contains("841.8"), "page size missing");
        // Text is embedded as a font, not drawn as an image.
        assert!(s.contains("/FontFile") || s.contains("/Font"), "no font in PDF");
    }
}
