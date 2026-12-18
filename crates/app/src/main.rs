// Release builds on Windows are GUI apps without a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod assist;
mod canvas;
mod clipboard;
mod editor;
mod fills;
mod print;
mod tools;

use std::path::PathBuf;

/// The window and taskbar icon (the 256 px PNG from packaging/icons).
fn icon() -> eframe::egui::IconData {
    let png = include_bytes!("../../../packaging/icons/rgdraw-256.png");
    match rgdraw_render::tiny_skia::Pixmap::decode_png(png) {
        Ok(pm) => eframe::egui::IconData {
            rgba: pm
                .pixels()
                .iter()
                .flat_map(|p| {
                    let c = p.demultiply();
                    [c.red(), c.green(), c.blue(), c.alpha()]
                })
                .collect(),
            width: pm.width(),
            height: pm.height(),
        },
        Err(_) => eframe::egui::IconData::default(),
    }
}

fn run(renderer: eframe::Renderer, file: Option<PathBuf>) -> eframe::Result {
    let options = eframe::NativeOptions {
        renderer,
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("RGDraw")
            .with_app_id("rgdraw")
            .with_inner_size([1200.0, 820.0])
            .with_min_inner_size([640.0, 420.0])
            .with_drag_and_drop(true)
            .with_icon(icon()),
        // Deliver Ctrl+C/X/V, Shift+Del, Ctrl+Ins and Shift+Ins as plain key events:
        // Draw 3's classic keys give some of them other meanings (Ctrl+V = View
        // Previous), so the app maps them itself.
        clipboard_shortcuts: false,
        ..Default::default()
    };
    eframe::run_native("RGDraw", options, Box::new(move |cc| Ok(Box::new(app::DrawApp::new(cc, file)))))
}

fn main() -> eframe::Result {
    let file = std::env::args_os().nth(1).map(PathBuf::from);
    // Renderer choice. RGDRAW_RENDERER=glow forces OpenGL, =wgpu forces wgpu
    // (whose backend WGPU_BACKEND=dx12/vulkan/opengl can pick).
    //
    // Windows defaults to OpenGL: on a Windows 11 PC (November 2026) wgpu crashed
    // on start-up with an access violation under both DirectX 12 and Vulkan, and a
    // crash can't be caught to fall back, while OpenGL ran fine. Elsewhere wgpu is
    // tried first (Metal on macOS, Vulkan or OpenGL on Linux), falling back to
    // OpenGL if it reports an error.
    let forced = std::env::var("RGDRAW_RENDERER").ok();
    match forced.as_deref() {
        Some("glow") => run(eframe::Renderer::Glow, file),
        Some("wgpu") => run(eframe::Renderer::Wgpu, file),
        _ if cfg!(windows) => run(eframe::Renderer::Glow, file),
        _ => run(eframe::Renderer::Wgpu, file.clone()).or_else(|e| {
            eprintln!("RGDraw: wgpu renderer failed ({e}); trying OpenGL");
            run(eframe::Renderer::Glow, file)
        }),
    }
}
