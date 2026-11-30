//! Writes `samples/showcase.svg`, a drawing that uses every symbol kind and style.
//! Run: `cargo run -p rgdraw-core --example showcase [out.svg]`

#![allow(clippy::field_reassign_with_default)]

use rgdraw_core::kurbo::{Affine, BezPath, Point, Rect};
use rgdraw_core::model::*;
use rgdraw_core::{svg, Color};

fn style() -> Style {
    Style::default()
}

fn main() {
    let mut doc = Document::new();
    doc.title = Some("RGDraw showcase".into());
    let ink = Color::rgb(30, 30, 40);
    let label = |doc: &mut Document, x: f64, y: f64, s: &str| {
        let mut t = Text::new(Point::new(x, y), s);
        t.font.size = 13.0;
        t.align = TextAlign::Center;
        let mut st = style();
        st.fill = Fill::Solid(ink);
        doc.symbols.push(Symbol::new(SymbolKind::Text(t)).with_style(st));
    };

    // Title.
    let mut t = Text::new(Point::new(408.0, 80.0), "RGDraw showcase");
    t.font = Font { family: "sans-serif".into(), size: 32.0, bold: true, italic: false, underline: false };
    t.align = TextAlign::Center;
    let mut st = style();
    st.fill = Fill::Solid(Color::rgb(20, 60, 140));
    doc.symbols.push(Symbol::new(SymbolKind::Text(t)).with_style(st).with_name("Title"));

    // Row 1: basic shapes.
    let mut s = style();
    s.fill = Fill::Solid(Color::rgb(230, 70, 60));
    s.line.width = LineWidth::Width(2.0);
    doc.symbols.push(
        Symbol::new(SymbolKind::Rect { rect: Rect::new(60.0, 130.0, 200.0, 220.0), rx: 0.0, ry: 0.0 }).with_style(s),
    );
    label(&mut doc, 130.0, 245.0, "Rectangle");

    let mut s = style();
    s.fill = Fill::Solid(Color::rgb(250, 200, 50));
    s.line.width = LineWidth::Width(2.0);
    doc.symbols.push(
        Symbol::new(SymbolKind::Rect { rect: Rect::new(240.0, 130.0, 380.0, 220.0), rx: 20.0, ry: 20.0 }).with_style(s),
    );
    label(&mut doc, 310.0, 245.0, "Rounded rectangle");

    let mut s = style();
    s.fill = Fill::Solid(Color::rgb(80, 170, 90));
    s.line.width = LineWidth::Width(2.0);
    doc.symbols
        .push(Symbol::new(SymbolKind::Ellipse { center: Point::new(490.0, 175.0), rx: 70.0, ry: 45.0 }).with_style(s));
    label(&mut doc, 490.0, 245.0, "Ellipse");

    let mut s = style();
    s.fill = Fill::Solid(Color::rgb(90, 120, 220));
    s.line.width = LineWidth::Width(2.0);
    s.line.join = LineJoin::Miter;
    let star: Vec<Point> = (0..10)
        .map(|i| {
            let a = (i as f64 * 36.0 - 90.0).to_radians();
            let r = if i % 2 == 0 { 50.0 } else { 20.0 };
            Point::new(670.0 + r * a.cos(), 178.0 + r * a.sin())
        })
        .collect();
    doc.symbols.push(Symbol::new(SymbolKind::Polyline { points: star, closed: true }).with_style(s));
    label(&mut doc, 670.0, 245.0, "Polygon");

    // Row 2: lines and curves.
    let mut s = style();
    s.line.width = LineWidth::Width(3.0);
    s.line.end = LineEnd::Arrow;
    s.line.start = LineEnd::Circle;
    s.line.color = Color::rgb(160, 30, 30);
    doc.symbols.push(
        Symbol::new(SymbolKind::Line { p0: Point::new(60.0, 330.0), p1: Point::new(200.0, 280.0) }).with_style(s),
    );
    label(&mut doc, 130.0, 360.0, "Line with ends");

    let mut s = style();
    s.line.width = LineWidth::Width(2.0);
    s.line.dash = Dash::DashDot;
    s.line.end = LineEnd::OpenArrow;
    doc.symbols.push(
        Symbol::new(SymbolKind::Polyline {
            points: vec![
                Point::new(240.0, 330.0),
                Point::new(280.0, 280.0),
                Point::new(320.0, 330.0),
                Point::new(370.0, 280.0),
            ],
            closed: false,
        })
        .with_style(s),
    );
    label(&mut doc, 310.0, 360.0, "Dashed polyline");

    let mut p = BezPath::new();
    p.move_to((430.0, 330.0));
    p.curve_to((440.0, 250.0), (500.0, 360.0), (550.0, 285.0));
    let mut s = style();
    s.line.width = LineWidth::Width(4.0);
    s.line.color = Color::rgb(120, 40, 160);
    doc.symbols.push(
        Symbol::new(SymbolKind::Curve(Curve {
            path: p,
            nodes: vec![NodeKind::Cusp, NodeKind::Cusp],
            connected: false,
            chain: false,
        }))
        .with_style(s),
    );
    label(&mut doc, 490.0, 360.0, "Curve");

    let mut fh = BezPath::new();
    fh.move_to((610.0, 310.0));
    for i in 1..=6 {
        let x = 610.0 + i as f64 * 20.0;
        let y = if i % 2 == 0 { 310.0 } else { 285.0 };
        fh.quad_to((x - 10.0, y + if i % 2 == 0 { -25.0 } else { 25.0 }), (x, y));
    }
    doc.symbols.push(Symbol::new(SymbolKind::Freehand { path: fh }).with_style(style()));
    label(&mut doc, 670.0, 360.0, "Freehand (hairline)");

    // Row 3: pie, arc, fills.
    let mut s = style();
    s.fill = Fill::Solid(Color::rgb(240, 140, 40));
    s.line.width = LineWidth::Width(1.5);
    doc.symbols.push(
        Symbol::new(SymbolKind::Pie(EllipticArc {
            center: Point::new(130.0, 440.0),
            rx: 55.0,
            ry: 50.0,
            start_angle: 30.0,
            sweep_angle: 300.0,
        }))
        .with_style(s),
    );
    label(&mut doc, 130.0, 515.0, "Pie");

    let mut s = style();
    s.line.width = LineWidth::Width(5.0);
    s.line.color = Color::rgb(20, 140, 160);
    doc.symbols.push(
        Symbol::new(SymbolKind::Arc(EllipticArc {
            center: Point::new(310.0, 450.0),
            rx: 60.0,
            ry: 45.0,
            start_angle: 180.0,
            sweep_angle: 180.0,
        }))
        .with_style(s),
    );
    label(&mut doc, 310.0, 515.0, "Arc");

    let mut s = style();
    s.fill = Fill::Hatch { style: HatchStyle::DiagonalCross, color: Color::rgb(0, 80, 160) };
    s.background = Background { color: Color::rgb(220, 235, 255), opaque: true };
    s.line.width = LineWidth::Width(1.5);
    doc.symbols.push(
        Symbol::new(SymbolKind::Rect { rect: Rect::new(430.0, 400.0, 550.0, 490.0), rx: 0.0, ry: 0.0 }).with_style(s),
    );
    label(&mut doc, 490.0, 515.0, "Hatch fill");

    let mut s = style();
    s.fill = Fill::Pattern { bits: [0x81, 0x42, 0x24, 0x18, 0x18, 0x24, 0x42, 0x81], color: Color::rgb(150, 0, 60) };
    s.line.width = LineWidth::Width(1.5);
    doc.symbols
        .push(Symbol::new(SymbolKind::Ellipse { center: Point::new(670.0, 445.0), rx: 60.0, ry: 45.0 }).with_style(s));
    label(&mut doc, 670.0, 515.0, "Bitmap pattern");

    // Row 4: gradients, rotation, group.
    let mut s = style();
    s.fill = Fill::Gradient(Gradient::linear(0.0, Color::rgb(255, 230, 0), Color::rgb(220, 0, 80)));
    s.line.visible = false;
    doc.symbols.push(
        Symbol::new(SymbolKind::Rect { rect: Rect::new(60.0, 560.0, 200.0, 650.0), rx: 8.0, ry: 8.0 }).with_style(s),
    );
    label(&mut doc, 130.0, 675.0, "Linear gradient");

    let mut s = style();
    s.fill = Fill::Gradient(Gradient {
        kind: GradientKind::Radial { center: Point::new(0.5, 0.5), radius: 0.5, focus: Point::new(0.35, 0.35) },
        stops: vec![(0.0, Color::WHITE), (1.0, Color::rgb(30, 90, 200))],
    });
    s.line.visible = false;
    doc.symbols
        .push(Symbol::new(SymbolKind::Ellipse { center: Point::new(310.0, 605.0), rx: 50.0, ry: 50.0 }).with_style(s));
    label(&mut doc, 310.0, 675.0, "Radial gradient");

    let mut s = style();
    s.fill = Fill::Solid(Color::rgba(60, 160, 220, 160));
    s.line.width = LineWidth::Width(2.0);
    let c = Point::new(490.0, 605.0);
    doc.symbols.push(
        Symbol::new(SymbolKind::Rect {
            rect: Rect::new(c.x - 50.0, c.y - 30.0, c.x + 50.0, c.y + 30.0),
            rx: 0.0,
            ry: 0.0,
        })
        .with_style(s)
        .with_transform(
            Affine::translate(c.to_vec2())
                * Affine::rotate(-0.4)
                * Affine::skew(0.3, 0.0)
                * Affine::translate(-c.to_vec2()),
        ),
    );
    label(&mut doc, 490.0, 675.0, "Rotated + slanted");

    let mut kids = Vec::new();
    for i in 0..5 {
        let k = i as f64 / 4.0;
        let mut s = style();
        s.fill = Fill::Solid(Color::rgb((40.0 + 200.0 * k) as u8, 80, (220.0 - 180.0 * k) as u8));
        let r = 20.0 + 6.0 * i as f64;
        kids.push(
            Symbol::new(SymbolKind::Ellipse { center: Point::new(620.0 + 25.0 * i as f64, 605.0), rx: r, ry: r })
                .with_style(s),
        );
    }
    doc.symbols.push(
        Symbol::new(SymbolKind::Group(Group {
            children: kids,
            blend: Some(Blend { steps: 3, reverse_points: false }),
        }))
        .with_name("Blend group"),
    );
    label(&mut doc, 670.0, 675.0, "Blend group");

    // Footer text block.
    let mut t =
        Text::new(Point::new(60.0, 760.0), "Multi-line text, left justified.\nSaved as plain SVG with draw: extras.");
    t.font.size = 15.0;
    t.font.italic = true;
    let mut st = style();
    st.fill = Fill::Solid(ink);
    doc.symbols.push(Symbol::new(SymbolKind::Text(t)).with_style(st));

    doc.palette = rgdraw_core::color::default_palette();
    let out = std::env::args().nth(1).unwrap_or_else(|| "samples/showcase.svg".into());
    std::fs::write(&out, svg::write_svg(&doc)).expect("write");
    eprintln!("wrote {out}");
}
