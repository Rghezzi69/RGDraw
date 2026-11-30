//! Printing on Windows: the system Print and Print Setup dialogs, then the
//! drawing rendered at the printer's resolution and sent to it in strips with
//! StretchDIBits. The printer, paper and other settings chosen are kept for the
//! next job (as Draw 3 did through Printer Setup).

use super::Job;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use rgdraw_core::kurbo::Rect;
use rgdraw_core::model::Page;
use rgdraw_render::print::{band, band_rows, layout, paper_name, Paper};
use rgdraw_render::RenderOptions;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{GlobalFree, HGLOBAL, HWND};
use windows_sys::Win32::Graphics::Gdi::{
    DeleteDC, GetDeviceCaps, StretchDIBits, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DEVMODEW, DIB_RGB_COLORS,
    DMORIENT_LANDSCAPE, DMORIENT_PORTRAIT, DMPAPER_A3, DMPAPER_A4, DMPAPER_A5, DMPAPER_LEGAL, DMPAPER_LETTER,
    DMPAPER_TABLOID, DM_ORIENTATION, DM_PAPERSIZE, HDC, HORZRES, LOGPIXELSX, LOGPIXELSY, PHYSICALHEIGHT,
    PHYSICALOFFSETX, PHYSICALOFFSETY, PHYSICALWIDTH, SRCCOPY, VERTRES,
};
use windows_sys::Win32::Storage::Xps::{AbortDoc, EndDoc, EndPage, StartDocW, StartPage, DOCINFOW};
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows_sys::Win32::UI::Controls::Dialogs::{
    CommDlgExtendedError, PrintDlgW, DEVNAMES, PD_NOPAGENUMS, PD_NOSELECTION, PD_PRINTSETUP, PD_RETURNDC,
    PD_RETURNDEFAULT, PD_USEDEVMODECOPIESANDCOLLATE, PRINTDLGEX_FLAGS, PRINTDLGW,
};

/// The window that owns the dialogs, so they stay in front of it.
pub fn owner(frame: &eframe::Frame) -> HWND {
    match frame.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get() as HWND,
        _ => null_mut(),
    }
}

/// The printer settings (DEVMODE and DEVNAMES) chosen so far.
pub struct Session {
    dev_mode: HGLOBAL,
    dev_names: HGLOBAL,
    /// The drawing page size the paper and orientation were last set for.
    tuned_for: Option<(i64, i64)>,
}

impl Default for Session {
    fn default() -> Self {
        Session { dev_mode: null_mut(), dev_names: null_mut(), tuned_for: None }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: both handles came from PrintDlgW and are ours to free.
        unsafe {
            if !self.dev_mode.is_null() {
                GlobalFree(self.dev_mode);
            }
            if !self.dev_names.is_null() {
                GlobalFree(self.dev_names);
            }
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn dialog_error() -> String {
    // SAFETY: no arguments; reports the last common-dialog error.
    let e = unsafe { CommDlgExtendedError() };
    match e {
        0x1008 => {
            "No printer is installed. Add one in Windows Settings > Bluetooth & devices > Printers & scanners.".into()
        }
        _ => format!("The print dialog failed (error {e:#06x})."),
    }
}

impl Session {
    /// The default printer's settings, if none have been chosen yet.
    fn ensure_defaults(&mut self) -> Result<(), String> {
        if !self.dev_mode.is_null() {
            return Ok(());
        }
        // SAFETY: a zeroed PRINTDLGW with its size set is a valid request.
        unsafe {
            let mut pd: PRINTDLGW = zeroed();
            pd.lStructSize = size_of::<PRINTDLGW>() as u32;
            pd.Flags = PD_RETURNDEFAULT;
            if PrintDlgW(&mut pd) == 0 {
                return Err(dialog_error());
            }
            self.dev_mode = pd.hDevMode;
            self.dev_names = pd.hDevNames;
        }
        Ok(())
    }

    /// Match the paper size and orientation to the drawing's page, when the
    /// page has changed since last time (so choices made in the dialog stick).
    fn tune(&mut self, page: &Page) {
        let key = (page.width.round() as i64, page.height.round() as i64);
        if self.tuned_for == Some(key) || self.dev_mode.is_null() {
            return;
        }
        self.tuned_for = Some(key);
        let paper = match paper_name(page.width, page.height) {
            Some("A4") => Some(DMPAPER_A4),
            Some("A3") => Some(DMPAPER_A3),
            Some("A5") => Some(DMPAPER_A5),
            Some("Letter") => Some(DMPAPER_LETTER),
            Some("Legal") => Some(DMPAPER_LEGAL),
            Some("Tabloid") => Some(DMPAPER_TABLOID),
            _ => None,
        };
        // SAFETY: dev_mode is a DEVMODEW from PrintDlgW; locked while written.
        unsafe {
            let dm = GlobalLock(self.dev_mode) as *mut DEVMODEW;
            if dm.is_null() {
                return;
            }
            let landscape = page.width > page.height;
            (*dm).dmFields |= DM_ORIENTATION;
            (*dm).Anonymous1.Anonymous1.dmOrientation =
                (if landscape { DMORIENT_LANDSCAPE } else { DMORIENT_PORTRAIT }) as i16;
            if let Some(p) = paper {
                (*dm).dmFields |= DM_PAPERSIZE;
                (*dm).Anonymous1.Anonymous1.dmPaperSize = p as i16;
            }
            GlobalUnlock(self.dev_mode);
        }
    }

    /// The chosen printer's name.
    fn printer_name(&self) -> String {
        if self.dev_names.is_null() {
            return "the printer".into();
        }
        // SAFETY: DEVNAMES is followed by NUL-terminated UTF-16 strings at the
        // given character offsets; locked while read.
        unsafe {
            let base = GlobalLock(self.dev_names) as *const u16;
            if base.is_null() {
                return "the printer".into();
            }
            let names = base as *const DEVNAMES;
            let start = base.add((*names).wDeviceOffset as usize);
            let mut len = 0;
            while *start.add(len) != 0 && len < 512 {
                len += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(start, len));
            GlobalUnlock(self.dev_names);
            s
        }
    }

    /// Show the Print or Print Setup dialog. `None`: cancelled.
    fn dialog(&mut self, owner: HWND, flags: PRINTDLGEX_FLAGS) -> Result<Option<HDC>, String> {
        // SAFETY: PRINTDLGW set up as documented; the dialog may replace the
        // DEVMODE/DEVNAMES handles, which we keep.
        unsafe {
            let mut pd: PRINTDLGW = zeroed();
            pd.lStructSize = size_of::<PRINTDLGW>() as u32;
            pd.hwndOwner = owner;
            pd.hDevMode = self.dev_mode;
            pd.hDevNames = self.dev_names;
            pd.Flags = flags;
            pd.nCopies = 1;
            let ok = PrintDlgW(&mut pd) != 0;
            self.dev_mode = pd.hDevMode;
            self.dev_names = pd.hDevNames;
            if !ok {
                return if CommDlgExtendedError() == 0 { Ok(None) } else { Err(dialog_error()) };
            }
            Ok(Some(pd.hDC))
        }
    }

    /// File > Printer Setup. `Ok(None)`: cancelled.
    pub fn setup(&mut self, owner: HWND, page: Option<&Page>) -> Result<Option<String>, String> {
        self.ensure_defaults()?;
        if let Some(p) = page {
            self.tune(p);
        }
        Ok(self.dialog(owner, PD_PRINTSETUP)?.map(|_| format!("Printer: {}", self.printer_name())))
    }

    /// Print `job`. `Ok(None)`: cancelled.
    pub fn print(&mut self, owner: HWND, job: &Job) -> Result<Option<String>, String> {
        self.ensure_defaults()?;
        self.tune(&job.doc.page);
        let flags = PD_RETURNDC | PD_NOPAGENUMS | PD_NOSELECTION | PD_USEDEVMODECOPIESANDCOLLATE;
        let Some(hdc) = self.dialog(owner, flags)? else { return Ok(None) };
        if hdc.is_null() {
            return Err("The printer didn't provide a drawing surface.".into());
        }
        let result = print_to(hdc, job);
        // SAFETY: the DC came from PrintDlgW with PD_RETURNDC and is ours.
        unsafe {
            DeleteDC(hdc);
        }
        result.map(|()| Some(format!("Printed to {}", self.printer_name())))
    }
}

/// Render the job onto the printer DC, one strip at a time.
fn print_to(hdc: HDC, job: &Job) -> Result<(), String> {
    // SAFETY: hdc is a valid printer DC for the whole function.
    let cap = |i: u32| unsafe { GetDeviceCaps(hdc, i as _) } as f64;
    let paper = Paper {
        width: cap(PHYSICALWIDTH),
        height: cap(PHYSICALHEIGHT),
        printable: Rect::from_origin_size((cap(PHYSICALOFFSETX), cap(PHYSICALOFFSETY)), (cap(HORZRES), cap(VERTRES))),
        dpi_x: cap(LOGPIXELSX),
        dpi_y: cap(LOGPIXELSY),
    };
    if paper.dpi_x <= 0.0 || paper.dpi_y <= 0.0 || paper.printable.width() < 1.0 || paper.printable.height() < 1.0 {
        return Err("The printer reported no printable area.".into());
    }
    let map = layout(job.area, &paper, job.fit);
    let clip = map.transform_rect_bbox(job.area).intersect(paper.printable);
    let opts = RenderOptions { base_dir: job.base_dir.clone() };
    let (w, h) = (paper.printable.width() as u32, paper.printable.height() as u32);
    let rows = band_rows(w);
    let stride = ((w as usize * 3) + 3) & !3;
    let mut bits = vec![255u8; stride * rows as usize];
    let title = wide(&job.title);
    // SAFETY: GDI calls on a valid DC with buffers that outlive each call.
    unsafe {
        let di = DOCINFOW {
            cbSize: size_of::<DOCINFOW>() as i32,
            lpszDocName: title.as_ptr(),
            lpszOutput: null(),
            lpszDatatype: null(),
            fwType: 0,
        };
        if StartDocW(hdc, &di) <= 0 {
            return Err("Couldn't start the print job.".into());
        }
        if StartPage(hdc) <= 0 {
            AbortDoc(hdc);
            return Err("Couldn't start the page.".into());
        }
        let mut y = 0u32;
        while y < h {
            let bh = rows.min(h - y);
            let Some(pm) =
                band(&job.doc, map, (paper.printable.x0, paper.printable.y0 + y as f64), (w, bh), clip, &opts)
            else {
                AbortDoc(hdc);
                return Err("Not enough memory to print.".into());
            };
            let data = pm.data();
            if data.iter().all(|&b| b == 255) {
                // Blank strip: nothing to send.
                y += bh;
                continue;
            }
            // RGBA (opaque, on white) to top-down 24-bit BGR rows.
            for row in 0..bh as usize {
                let src = &data[row * w as usize * 4..(row + 1) * w as usize * 4];
                let dst = &mut bits[row * stride..row * stride + w as usize * 3];
                for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(3)) {
                    d[0] = s[2];
                    d[1] = s[1];
                    d[2] = s[0];
                }
            }
            let mut bmi: BITMAPINFO = zeroed();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(bh as i32), // negative: rows run top to bottom
                biPlanes: 1,
                biBitCount: 24,
                biCompression: BI_RGB,
                ..zeroed()
            };
            let done = StretchDIBits(
                hdc,
                0,
                y as i32,
                w as i32,
                bh as i32,
                0,
                0,
                w as i32,
                bh as i32,
                bits.as_ptr() as *const c_void,
                &bmi,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            if done == 0 {
                AbortDoc(hdc);
                return Err("The printer driver refused the picture data.".into());
            }
            y += bh;
        }
        if EndPage(hdc) <= 0 {
            AbortDoc(hdc);
            return Err("Couldn't finish the page.".into());
        }
        if EndDoc(hdc) <= 0 {
            return Err("Couldn't finish the print job.".into());
        }
    }
    Ok(())
}
