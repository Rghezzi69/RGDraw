//! The system clipboard, for pasting pictures copied in other programs (a
//! screenshot, a picture from a web page or Paint) into the drawing.
//!
//! RGDraw objects are copied to RGDraw's own clipboard. Copying them also clears
//! the system clipboard, so Paste always takes whatever was copied last: a
//! picture copied after RGDraw objects wins, and RGDraw objects copied after a
//! picture win.

/// A handle on the system clipboard, kept for the life of the app (on Linux the
/// clipboard is served by the program that holds it).
pub struct SystemClipboard(Option<arboard::Clipboard>);

impl Default for SystemClipboard {
    fn default() -> Self {
        SystemClipboard(arboard::Clipboard::new().ok())
    }
}

impl SystemClipboard {
    /// The picture on the system clipboard, as PNG bytes, if there is one.
    pub fn picture(&mut self) -> Option<Vec<u8>> {
        let img = self.0.as_mut()?.get_image().ok()?;
        rgdraw_render::import::png_from_rgba(img.width as u32, img.height as u32, &img.bytes).ok()
    }

    /// RGDraw objects have just been copied: they replace whatever another
    /// program put on the clipboard.
    pub fn clear(&mut self) {
        if let Some(c) = self.0.as_mut() {
            let _ = c.clear();
        }
    }
}
