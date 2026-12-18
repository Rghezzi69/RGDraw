//! File > Import: PNG and JPEG pictures, embedded in the drawing as `data:` URIs so
//! the SVG file stays self-contained.

use rgdraw_core::kurbo::Rect;
use rgdraw_core::model::{Bitmap, Page, Symbol, SymbolKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
}

impl ImageFormat {
    pub fn detect(bytes: &[u8]) -> Option<ImageFormat> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(ImageFormat::Png)
        } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            Some(ImageFormat::Jpeg)
        } else {
            None
        }
    }

    fn mime(self) -> &'static str {
        match self {
            ImageFormat::Png => "image/png",
            ImageFormat::Jpeg => "image/jpeg",
        }
    }
}

/// Decode a PNG or JPEG into a premultiplied pixmap.
pub fn decode(bytes: &[u8]) -> Option<tiny_skia::Pixmap> {
    match ImageFormat::detect(bytes)? {
        ImageFormat::Png => tiny_skia::Pixmap::decode_png(bytes).ok(),
        ImageFormat::Jpeg => {
            use zune_jpeg::zune_core::colorspace::ColorSpace;
            use zune_jpeg::zune_core::options::DecoderOptions;
            let opts = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
            let mut dec = zune_jpeg::JpegDecoder::new_with_options(bytes, opts);
            let rgba = dec.decode().ok()?;
            let (w, h) = dec.dimensions()?;
            let mut pm = tiny_skia::Pixmap::new(w as u32, h as u32)?;
            // JPEG has no transparency, so the data is already "premultiplied".
            if rgba.len() != pm.data().len() {
                return None;
            }
            pm.data_mut().copy_from_slice(&rgba);
            Some(pm)
        }
    }
}

/// PNG bytes for a picture given as straight (not premultiplied) RGBA rows,
/// as the system clipboard hands them over.
pub fn png_from_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    if rgba.len() != width as usize * height as usize * 4 {
        return Err("the picture's size and data don't match".into());
    }
    let mut pm = tiny_skia::Pixmap::new(width, height).ok_or("the picture is empty or too large")?;
    for (dst, src) in pm.pixels_mut().iter_mut().zip(rgba.chunks_exact(4)) {
        *dst = tiny_skia::ColorU8::from_rgba(src[0], src[1], src[2], src[3]).premultiply();
    }
    pm.encode_png().map_err(|e| e.to_string())
}

pub fn base64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A bitmap symbol for an image file's bytes: natural size at 96 pixels per inch,
/// shrunk to fit inside the page margins if it's bigger, centred on the page.
pub fn bitmap_symbol(bytes: &[u8], page: &Page) -> Result<Symbol, String> {
    let fmt = ImageFormat::detect(bytes).ok_or("not a PNG or JPEG file")?;
    let img = decode(bytes).ok_or("the picture couldn't be read (damaged or unsupported variant)")?;
    let (w, h) = (img.width() as f64, img.height() as f64);
    let m = &page.margins;
    let room = Rect::new(m.left, m.top, page.width - m.right, page.height - m.bottom);
    let k = (room.width() / w).min(room.height() / h).min(1.0);
    let (dw, dh) = (w * k, h * k);
    let c = room.center();
    let rect = Rect::new(c.x - dw / 2.0, c.y - dh / 2.0, c.x + dw / 2.0, c.y + dh / 2.0);
    let href = format!("data:{};base64,{}", fmt.mime(), base64_encode(bytes));
    Ok(Symbol::new(SymbolKind::Bitmap(Bitmap { rect, href })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny_png(w: u32, h: u32) -> Vec<u8> {
        let mut pm = tiny_skia::Pixmap::new(w, h).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(0, 200, 0, 255));
        pm.encode_png().unwrap()
    }

    #[test]
    fn base64_matches_known_values() {
        assert_eq!(base64_encode(b"hello"), "aGVsbG8=");
        assert_eq!(base64_encode(b"hi!"), "aGkh");
        assert_eq!(base64_encode(b""), "");
    }

    #[test]
    fn png_import_sizes_and_centres() {
        let page = Page::default();
        let s = bitmap_symbol(&tiny_png(96, 48), &page).unwrap();
        let SymbolKind::Bitmap(b) = &s.kind else { panic!() };
        assert_eq!((b.rect.width(), b.rect.height()), (96.0, 48.0));
        assert!((b.rect.center().x - page.width / 2.0).abs() < 1e-9);
        assert!(b.href.starts_with("data:image/png;base64,iVBOR"));
        // Huge pictures shrink to the space inside the margins.
        let big = bitmap_symbol(&tiny_png(4000, 1000), &page).unwrap();
        let SymbolKind::Bitmap(b) = &big.kind else { panic!() };
        let inside = page.width - page.margins.left - page.margins.right;
        assert!((b.rect.width() - inside).abs() < 1e-6);
        assert!((b.rect.width() / b.rect.height() - 4.0).abs() < 1e-9);
        assert!(bitmap_symbol(b"GIF89a....", &page).is_err());
    }

    #[test]
    fn jpeg_decodes_and_imports() {
        let jpeg = include_bytes!("../testdata/red4x2.jpg");
        let pm = decode(jpeg).expect("decode");
        assert_eq!((pm.width(), pm.height()), (4, 2));
        let p = pm.pixel(1, 1).unwrap();
        assert!(p.red() > 240 && p.green() < 20 && p.alpha() == 255);
        let s = bitmap_symbol(jpeg, &Page::default()).unwrap();
        let SymbolKind::Bitmap(b) = &s.kind else { panic!() };
        assert!(b.href.starts_with("data:image/jpeg;base64,/9j/"));
        // A truncated file fails cleanly rather than panicking.
        assert!(decode(&jpeg[..40]).is_none());
    }

    #[test]
    fn clipboard_pixels_to_png() {
        // 2 x 1: opaque red, half-transparent blue.
        let rgba = [255, 0, 0, 255, 0, 0, 255, 128];
        let png = png_from_rgba(2, 1, &rgba).unwrap();
        assert_eq!(ImageFormat::detect(&png), Some(ImageFormat::Png));
        let pm = decode(&png).unwrap();
        assert_eq!((pm.width(), pm.height()), (2, 1));
        let p = pm.pixel(1, 0).unwrap().demultiply();
        assert_eq!((p.blue(), p.alpha()), (255, 128));
        assert!(png_from_rgba(3, 3, &rgba).is_err());
        // It goes into a drawing like an imported file.
        let sym = bitmap_symbol(&png, &Page::default()).unwrap();
        assert!(matches!(sym.kind, rgdraw_core::model::SymbolKind::Bitmap(_)));
    }
}
