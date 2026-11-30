//! Printing helpers shared by every platform: where the drawing goes on the
//! paper, rendering it in strips at the printer's resolution, and the drawing
//! cut down to one area (for Print View through a PDF).

use crate::{render, RenderOptions};
use rgdraw_core::kurbo::{Affine, Rect, Vec2};
use rgdraw_core::model::{Group, Margins, Symbol, SymbolKind, PAGE_SIZES};
use rgdraw_core::Document;

/// The printer's sheet in device pixels, as the printer driver reports it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paper {
    pub width: f64,
    pub height: f64,
    /// The area the printer can mark, measured from the sheet's top-left corner.
    pub printable: Rect,
    pub dpi_x: f64,
    pub dpi_y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// Print Page: actual size with the page's top-left on the sheet's, or
    /// (`reduce`, Preferences > Page > Reduce to Fit) shrunk to the printable
    /// area if it doesn't fit.
    Page { reduce: bool },
    /// Print View: the area in the window, as large as fits the printable area.
    View,
}

/// Maps page px to sheet device pixels for printing `area` (page px).
pub fn layout(area: Rect, paper: &Paper, fit: Fit) -> Affine {
    let (kx, ky) = (paper.dpi_x / 96.0, paper.dpi_y / 96.0);
    let (w, h) = (area.width() * kx, area.height() * ky);
    let p = paper.printable;
    let fitted = |s: f64| {
        // Scale `s` about the area, centred in the printable area.
        let c = area.center();
        Affine::translate(p.center().to_vec2())
            * Affine::scale_non_uniform(kx * s, ky * s)
            * Affine::translate(-c.to_vec2())
    };
    let fit_scale = (p.width() / w).min(p.height() / h);
    match fit {
        Fit::Page { reduce } if reduce && (w > p.width() + 0.5 || h > p.height() + 0.5) => fitted(fit_scale),
        Fit::Page { .. } => Affine::scale_non_uniform(kx, ky) * Affine::translate(-area.origin().to_vec2()),
        Fit::View => fitted(fit_scale),
    }
}

/// Render the strip of the sheet with top-left `at` and size `size` (device
/// pixels) onto white, with `map` from [`layout`]. Anything outside
/// `clip` (sheet device pixels; the printed area) stays white.
pub fn band(
    doc: &Document,
    map: Affine,
    at: (f64, f64),
    size: (u32, u32),
    clip: Rect,
    opts: &RenderOptions,
) -> Option<tiny_skia::Pixmap> {
    let ((x0, y0), (w, h)) = (at, size);
    let mut pm = tiny_skia::Pixmap::new(w, h)?;
    pm.fill(tiny_skia::Color::WHITE);
    let view = Affine::translate((-x0, -y0)) * map;
    render(doc, &mut pm.as_mut(), view, opts);
    // Whiten what falls outside the clip.
    let c = clip - Vec2::new(x0, y0);
    let (cx0, cy0) = (c.x0.floor().max(0.0) as u32, c.y0.floor().max(0.0) as u32);
    let (cx1, cy1) = (c.x1.ceil().clamp(0.0, w as f64) as u32, c.y1.ceil().clamp(0.0, h as f64) as u32);
    if cx0 > 0 || cy0 > 0 || cx1 < w || cy1 < h {
        let data = pm.data_mut();
        for y in 0..h {
            for x in 0..w {
                if x < cx0 || x >= cx1 || y < cy0 || y >= cy1 {
                    let i = ((y * w + x) * 4) as usize;
                    data[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
    }
    Some(pm)
}

/// Rows per strip so that one strip of `width` pixels stays near 24 MB.
pub fn band_rows(width: u32) -> u32 {
    (24_000_000 / (width.max(1) as u64 * 4)).clamp(16, 4096) as u32
}

/// A drawing whose page is just `area` of `doc` (Print View through a PDF).
pub fn area_document(doc: &Document, area: Rect) -> Document {
    let mut d = doc.clone();
    d.page.width = area.width();
    d.page.height = area.height();
    d.page.margins = Margins::uniform(0.0);
    let children = std::mem::take(&mut d.symbols);
    let mut g = Symbol::new(SymbolKind::Group(Group { children, blend: None }));
    g.transform = Affine::translate((-area.x0, -area.y0));
    d.symbols = vec![g];
    d
}

/// The standard paper name for a page size, in either orientation.
pub fn paper_name(width: f64, height: f64) -> Option<&'static str> {
    let (a, b) = (width.min(height), width.max(height));
    PAGE_SIZES.iter().find(|(_, w, h)| (w - a).abs() < 1.0 && (h - b).abs() < 1.0).map(|(n, _, _)| *n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rgdraw_core::kurbo::{Point, Rect};
    use rgdraw_core::model::{Fill, PX_PER_CM};

    /// A4 at 600 dpi with 1/6 inch unprintable edges.
    fn a4_600() -> Paper {
        let (w, h) = (21.0 / 2.54 * 600.0, 29.7 / 2.54 * 600.0);
        Paper {
            width: w,
            height: h,
            printable: Rect::new(100.0, 100.0, w - 100.0, h - 100.0),
            dpi_x: 600.0,
            dpi_y: 600.0,
        }
    }

    #[test]
    fn page_prints_actual_size_from_the_corner() {
        let page = Rect::new(0.0, 0.0, 21.0 * PX_PER_CM, 29.7 * PX_PER_CM);
        let m = layout(page, &a4_600(), Fit::Page { reduce: false });
        // 1 cm on the page is 1 cm on paper, measured from the sheet's corner.
        let a = m * Point::new(PX_PER_CM, 2.0 * PX_PER_CM);
        assert!((a.x - 600.0 / 2.54).abs() < 1e-6 && (a.y - 1200.0 / 2.54).abs() < 1e-6);
        // A whole A4 page is bigger than an A4 sheet's printable area, so Reduce
        // to Fit shrinks it into that area.
        let r = layout(page, &a4_600(), Fit::Page { reduce: true }).transform_rect_bbox(page);
        assert!(r.width() < 21.0 / 2.54 * 600.0 && r.x0 >= 100.0 - 1e-6);
        // A small drawing page that fits is left at actual size.
        let a5 = Rect::new(0.0, 0.0, 14.8 * PX_PER_CM, 21.0 * PX_PER_CM);
        let m = layout(a5, &a4_600(), Fit::Page { reduce: true });
        assert_eq!(m, layout(a5, &a4_600(), Fit::Page { reduce: false }));
    }

    #[test]
    fn reduce_to_fit_shrinks_a3_onto_a4() {
        let page = Rect::new(0.0, 0.0, 29.7 * PX_PER_CM, 42.0 * PX_PER_CM);
        let paper = a4_600();
        let m = layout(page, &paper, Fit::Page { reduce: true });
        let r = m.transform_rect_bbox(page);
        assert!(r.x0 >= paper.printable.x0 - 1e-6 && r.x1 <= paper.printable.x1 + 1e-6);
        assert!(r.y0 >= paper.printable.y0 - 1e-6 && r.y1 <= paper.printable.y1 + 1e-6);
        // Without Reduce to Fit it prints at actual size (and is cut off).
        let m = layout(page, &paper, Fit::Page { reduce: false });
        assert!((m.transform_rect_bbox(page).width() - 29.7 / 2.54 * 600.0).abs() < 1e-6);
    }

    #[test]
    fn view_fills_the_printable_area() {
        let view = Rect::new(100.0, 100.0, 300.0, 200.0); // 2:1, wider than the paper
        let paper = a4_600();
        let r = layout(view, &paper, Fit::View).transform_rect_bbox(view);
        assert!((r.width() - paper.printable.width()).abs() < 1e-6);
        assert!((r.center().y - paper.printable.center().y).abs() < 1e-6);
    }

    #[test]
    fn bands_render_and_clip() {
        let mut d = Document::new();
        let mut s = Symbol::new(SymbolKind::Rect { rect: Rect::new(0.0, 0.0, 96.0, 96.0), rx: 0.0, ry: 0.0 });
        s.style.fill = Fill::Solid(rgdraw_core::Color::rgb(255, 0, 0));
        d.symbols.push(s);
        // 96 dpi, so 1 page px = 1 device px; band of rows 50..70.
        let paper = Paper {
            width: 816.0,
            height: 1056.0,
            printable: Rect::new(0.0, 0.0, 816.0, 1056.0),
            dpi_x: 96.0,
            dpi_y: 96.0,
        };
        let m = layout(d.page.rect(), &paper, Fit::Page { reduce: false });
        let clip = Rect::new(0.0, 0.0, 60.0, 1056.0);
        let pm = band(&d, m, (0.0, 50.0), (200, 20), clip, &RenderOptions::default()).unwrap();
        let px = |x: u32| pm.pixel(x, 10).unwrap();
        assert!(px(30).red() == 255 && px(30).green() < 10); // inside the square
        assert_eq!(px(80).green(), 255); // clipped: white although the square reaches 96
        assert_eq!(px(150).green(), 255); // outside the square
        assert!(band_rows(4960) >= 1000);
    }

    #[test]
    fn area_document_and_paper_names() {
        let mut d = Document::new();
        d.symbols.push(Symbol::new(SymbolKind::Line { p0: Point::new(100.0, 100.0), p1: Point::new(200.0, 150.0) }));
        let a = area_document(&d, Rect::new(100.0, 100.0, 300.0, 200.0));
        assert_eq!((a.page.width, a.page.height), (200.0, 100.0));
        assert_eq!(a.symbols[0].bounds(Affine::IDENTITY).unwrap().origin(), Point::new(0.0, 0.0));
        assert_eq!(paper_name(d.page.width, d.page.height), Some("A4"));
        assert_eq!(paper_name(d.page.height, d.page.width), Some("A4"));
        assert_eq!(paper_name(500.0, 500.0), None);
    }
}
