//! Printing on Linux and macOS: choose a printer in our dialog, then send a PDF
//! of the page (or of the area in the window) to CUPS with `lp`.

use super::{Job, Outcome};
use eframe::egui;
use rgdraw_render::print::{area_document, paper_name, Fit};
use std::process::Command;

#[derive(Default)]
pub struct Session {
    /// The printer chosen last (None: the system default).
    printer: Option<String>,
    dialog: Option<Dialog>,
}

struct Dialog {
    /// None: Printer Setup.
    job: Option<Job>,
    printers: Vec<String>,
    choice: usize,
    copies: u32,
}

/// Printer names, and the default printer, from `lpstat`.
fn printers() -> Result<(Vec<String>, Option<String>), String> {
    let run = |args: &[&str]| -> Result<String, String> {
        let out = Command::new("lpstat").args(args).output().map_err(|_| {
            "No printing system was found (CUPS's lpstat isn't installed). \
             Use File > Export to make a PDF and print that."
                .to_string()
        })?;
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let mut names: Vec<String> =
        run(&["-e"])?.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
    if names.is_empty() {
        // Older CUPS: "printer NAME is idle. ..."
        names = run(&["-p"])?
            .lines()
            .filter_map(|l| l.strip_prefix("printer "))
            .filter_map(|l| l.split_whitespace().next())
            .map(String::from)
            .collect();
    }
    // "system default destination: NAME"
    let default = run(&["-d"])?.lines().find_map(|l| l.split_once(": ").map(|(_, n)| n.trim().to_string()));
    Ok((names, default.filter(|d| !d.is_empty())))
}

/// `lp` arguments for a job (without the file).
pub(super) fn lp_args(job: &Job, printer: &str, copies: u32) -> Vec<String> {
    let mut a =
        vec!["-d".into(), printer.into(), "-n".into(), copies.max(1).to_string(), "-t".into(), job.title.clone()];
    let mut opt = |o: &str| {
        a.push("-o".into());
        a.push(o.into());
    };
    match job.fit {
        Fit::Page { reduce } => {
            if let Some(name) = paper_name(job.doc.page.width, job.doc.page.height) {
                opt(&format!("media={name}"));
            }
            // auto: shrink only if it doesn't fit; none: actual size.
            opt(if reduce { "print-scaling=auto" } else { "print-scaling=none" });
        }
        Fit::View => {
            opt("print-scaling=fit");
            opt("fit-to-page");
        }
    }
    a
}

fn send(job: &Job, printer: &str, copies: u32) -> Outcome {
    let doc = match job.fit {
        Fit::View => area_document(&job.doc, job.area),
        Fit::Page { .. } => job.doc.clone(),
    };
    let pdf = rgdraw_render::export::pdf(&doc, job.base_dir.as_deref())?;
    let path = std::env::temp_dir().join(format!("rgdraw-print-{}.pdf", std::process::id()));
    std::fs::write(&path, pdf).map_err(|e| format!("Couldn't write {}: {e}", path.display()))?;
    let out = Command::new("lp").args(lp_args(job, printer, copies)).arg(&path).output();
    // lp has handed the file to the print system by the time it returns.
    let _ = std::fs::remove_file(&path);
    let out = out.map_err(|e| format!("Couldn't run lp: {e}"))?;
    if out.status.success() {
        Ok(format!("Sent to {printer}"))
    } else {
        Err(format!("The printer refused the job:\n{}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

impl Session {
    pub fn is_open(&self) -> bool {
        self.dialog.is_some()
    }

    pub fn open(&mut self, job: Option<Job>) {
        let (printers, default) = printers().unwrap_or_default();
        let want = self.printer.clone().or(default);
        let choice = want.and_then(|w| printers.iter().position(|p| *p == w)).unwrap_or(0);
        self.dialog = Some(Dialog { job, printers, choice, copies: 1 });
    }

    pub fn ui(&mut self, ctx: &egui::Context) -> Option<Outcome> {
        let d = self.dialog.as_mut()?;
        let title = if d.job.is_some() { "Print" } else { "Printer Setup" };
        let mut close = false;
        let mut go = false;
        crate::app::dialog(ctx, title).resizable(false).show(ctx, |ui| {
            if d.printers.is_empty() {
                ui.label("No printers were found.");
                ui.label(
                    egui::RichText::new(
                        "Add one in your system's printer settings, or use File > Export to make a PDF.",
                    )
                    .weak(),
                );
            } else {
                ui.horizontal(|ui| {
                    ui.label("Printer");
                    egui::ComboBox::from_id_salt("printer").selected_text(&d.printers[d.choice]).show_ui(ui, |ui| {
                        for (i, p) in d.printers.iter().enumerate() {
                            ui.selectable_value(&mut d.choice, i, p);
                        }
                    });
                });
                if let Some(job) = &d.job {
                    ui.horizontal(|ui| {
                        ui.label("Copies");
                        ui.add(egui::DragValue::new(&mut d.copies).range(1..=99));
                    });
                    ui.label(egui::RichText::new(describe(job.fit)).weak());
                } else {
                    ui.label(
                        egui::RichText::new(
                            "Paper, quality and other printer options are in your system's printer settings.",
                        )
                        .weak(),
                    );
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                let ok = if d.job.is_some() { "Print" } else { "OK" };
                if ui.add_enabled(!d.printers.is_empty(), egui::Button::new(ok)).clicked() {
                    go = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        if !go {
            if close {
                self.dialog = None;
            }
            return None;
        }
        let d = self.dialog.take()?;
        let printer = d.printers.get(d.choice).cloned()?;
        self.printer = Some(printer.clone());
        Some(match &d.job {
            Some(job) => send(job, &printer, d.copies),
            None => Ok(format!("Printer: {printer}")),
        })
    }
}

/// A one-line description of what will be printed.
fn describe(fit: Fit) -> &'static str {
    match fit {
        Fit::Page { reduce: false } => "The page at actual size",
        Fit::Page { reduce: true } => "The page, reduced to fit the paper if it is too big",
        Fit::View => "What is in the window, as large as fits the paper",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rgdraw_core::kurbo::Rect;
    use rgdraw_core::Document;

    fn job(fit: Fit) -> Job {
        let doc = Document::new();
        Job { area: doc.page.rect(), doc, fit, title: "t.svg".into(), base_dir: None }
    }

    #[test]
    fn lp_options() {
        let a = lp_args(&job(Fit::Page { reduce: false }), "Office", 2);
        assert_eq!(&a[..6], ["-d", "Office", "-n", "2", "-t", "t.svg"]);
        assert!(a.windows(2).any(|w| w == ["-o", "media=A4"]));
        assert!(a.windows(2).any(|w| w == ["-o", "print-scaling=none"]));
        let a = lp_args(&job(Fit::Page { reduce: true }), "Office", 1);
        assert!(a.windows(2).any(|w| w == ["-o", "print-scaling=auto"]));
        let mut v = job(Fit::View);
        v.area = Rect::new(0.0, 0.0, 10.0, 10.0);
        let a = lp_args(&v, "Office", 1);
        assert!(a.windows(2).any(|w| w == ["-o", "print-scaling=fit"]));
        assert!(!a.iter().any(|s| s.starts_with("media=")));
    }
}
