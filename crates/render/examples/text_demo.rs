//! Writes `samples/text.svg`: wrapped paragraphs and text on curves.
//! Run: `cargo run -p rgdraw-render --example text_demo [out.svg]`

use rgdraw_core::kurbo::{BezPath, Point};
use rgdraw_core::model::*;
use rgdraw_core::{svg, Color};

fn text(origin: Point, s: &str, size_pt: f64) -> Text {
    let mut t = Text::new(origin, s);
    t.font.size = size_pt / 0.75;
    t
}

fn add(doc: &mut Document, t: Text, c: Color) {
    let st = Style { fill: Fill::Solid(c), ..Style::default() };
    doc.symbols.push(Symbol::new(SymbolKind::Text(t)).with_style(st));
}

fn main() {
    // The SVG writer wraps lines with the real text engine.
    rgdraw_render::text::install();
    let mut doc = Document::new();
    doc.title = Some("RGDraw text demo".into());
    let ink = Color::rgb(30, 30, 40);

    let mut title = text(Point::new(408.0, 90.0), "Text in RGDraw", 28.0);
    title.font.bold = true;
    title.align = TextAlign::Center;
    add(&mut doc, title, Color::rgb(20, 60, 140));

    let body = "Paragraph text wraps at word boundaries within the width set in Change > Paragraph, or the width of the box you drag with the Text tool.";
    for (i, (align, x)) in
        [(TextAlign::Left, 60.0), (TextAlign::Center, 408.0), (TextAlign::Right, 756.0)].into_iter().enumerate()
    {
        let mut t = text(Point::new(x, 160.0 + i as f64 * 120.0), body, 12.0);
        t.align = align;
        t.wrap_width = Some(if i == 1 { 400.0 } else { 300.0 });
        add(&mut doc, t, ink);
    }

    // Text round a circle, centred at the top (Fit Text to Curve on an ellipse).
    let c = Point::new(250.0, 680.0);
    let ring = EllipticArc { center: c, rx: 130.0, ry: 130.0, start_angle: 90.0, sweep_angle: 360.0 };
    let mut p = BezPath::new();
    p.move_to(ring.start_point());
    p.extend(ring.kurbo_arc().append_iter(0.05));
    let mut t = text(ring.start_point(), "Fit Text to Curve: round a circle", 16.0);
    t.path = Some(p);
    t.align = TextAlign::Center;
    add(&mut doc, t, Color::rgb(160, 30, 60));
    let mut circle = Symbol::new(SymbolKind::Ellipse { center: c, rx: 110.0, ry: 110.0 });
    circle.style.line.color = Color::rgb(200, 200, 210);
    doc.symbols.push(circle);

    // Text along a wave.
    let mut w = BezPath::new();
    w.move_to((440.0, 700.0));
    w.curve_to((520.0, 560.0), (600.0, 840.0), (760.0, 660.0));
    let mut t = text(Point::new(440.0, 700.0), "and along any curve you draw", 16.0);
    t.path = Some(w.clone());
    add(&mut doc, t, Color::rgb(20, 110, 60));
    let mut guide = Symbol::new(SymbolKind::Curve(Curve { path: w, nodes: vec![], connected: false, chain: false }));
    guide.style.line.color = Color::rgb(200, 200, 210);
    doc.symbols.push(guide);

    let out = std::env::args().nth(1).unwrap_or_else(|| "samples/text.svg".into());
    std::fs::write(&out, svg::write_svg(&doc)).expect("write");
    eprintln!("wrote {out}");
}
