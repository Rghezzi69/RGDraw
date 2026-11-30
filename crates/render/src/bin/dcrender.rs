//! Render a drawing's page to PNG or PDF: `dcrender in.svg out.png [scale]` or
//! `dcrender in.svg out.pdf`.

use rgdraw_render::{render_page_png, RenderOptions};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: dcrender <in.svg> <out.png> [scale, default 1 = 96 dpi]\n       dcrender <in.svg> <out.pdf>");
        return ExitCode::from(2);
    }
    let scale: f64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(1.0);
    let text = match std::fs::read_to_string(&args[1]) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{}: {e}", args[1]);
            return ExitCode::FAILURE;
        }
    };
    let r = match rgdraw_core::svg::read_svg(&text) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{}: {e}", args[1]);
            return ExitCode::FAILURE;
        }
    };
    for w in &r.warnings {
        eprintln!("warning: {w}");
    }
    let opts = RenderOptions { base_dir: std::path::Path::new(&args[1]).parent().map(|p| p.to_path_buf()) };
    let result = if args[2].to_ascii_lowercase().ends_with(".pdf") {
        rgdraw_render::export::pdf(&r.document, opts.base_dir.as_deref())
    } else {
        render_page_png(&r.document, scale, &opts)
    };
    match result {
        Ok(png) => match std::fs::write(&args[2], png) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{}: {e}", args[2]);
                ExitCode::FAILURE
            }
        },
        Err(e) => {
            eprintln!("render failed: {e}");
            ExitCode::FAILURE
        }
    }
}
