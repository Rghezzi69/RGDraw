//! File > Print (the page), Print View (F4: what is in the window), Print Page
//! (Shift+F4) and Printer Setup.
//!
//! Windows: the system Print and Print Setup dialogs, then the drawing is
//! rendered at the printer's resolution and sent in strips (`print/windows.rs`).
//! Linux and macOS: a small dialog of our own, then a PDF goes to CUPS with `lp`
//! (`print/cups.rs`).

use rgdraw_core::kurbo::Rect;
use rgdraw_core::Document;
use rgdraw_render::print::Fit;
use std::path::PathBuf;

#[cfg(not(windows))]
mod cups;
#[cfg(windows)]
mod windows;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Page,
    View,
    Setup,
}

/// What to print.
#[derive(Clone, Debug)]
pub struct Job {
    pub doc: Document,
    /// Page px: the page, or the area in the window.
    pub area: Rect,
    pub fit: Fit,
    pub title: String,
    pub base_dir: Option<PathBuf>,
}

/// Outcome to show: `Ok` text goes to the status bar, `Err` to an error box.
pub type Outcome = Result<String, String>;

/// Printer choice and settings kept between jobs, plus any open dialog.
#[derive(Default)]
pub struct Printing {
    #[cfg(windows)]
    session: windows::Session,
    #[cfg(not(windows))]
    session: cups::Session,
}

impl Printing {
    /// Print `job`, or (`setup`) show Printer Setup for its page. On Windows
    /// this shows the system dialog and prints before returning; elsewhere it
    /// opens our dialog and [`Printing::ui`] reports later.
    pub fn start(&mut self, frame: &eframe::Frame, setup: bool, job: Job) -> Option<Outcome> {
        #[cfg(windows)]
        {
            let owner = windows::owner(frame);
            if setup {
                self.session.setup(owner, Some(&job.doc.page)).transpose()
            } else {
                self.session.print(owner, &job).transpose()
            }
        }
        #[cfg(not(windows))]
        {
            let _ = frame;
            self.session.open((!setup).then_some(job));
            None
        }
    }

    /// Our dialog (Linux and macOS), drawn each frame.
    pub fn ui(&mut self, ctx: &eframe::egui::Context) -> Option<Outcome> {
        #[cfg(not(windows))]
        {
            self.session.ui(ctx)
        }
        #[cfg(windows)]
        {
            let _ = ctx;
            None
        }
    }

    pub fn is_open(&self) -> bool {
        #[cfg(not(windows))]
        {
            self.session.is_open()
        }
        #[cfg(windows)]
        {
            false
        }
    }
}
