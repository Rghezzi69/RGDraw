#![allow(clippy::field_reassign_with_default)]

use rgdraw_core::kurbo::{Affine, BezPath, Point, Rect};
use rgdraw_core::model::*;
use rgdraw_core::svg::{read_svg, write_svg, ReadError};
use rgdraw_core::Color;

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> SymbolKind {
    SymbolKind::Rect { rect: Rect::new(x0, y0, x1, y1), rx: 0.0, ry: 0.0 }
}

fn solid(c: Color) -> Style {
    Style { fill: Fill::Solid(c), ..Style::default() }
}

/// A document using every symbol kind and every Draw-specific setting.
fn kitchen_sink() -> Document {
    let mut doc = Document::new();
    doc.title = Some("Kitchen sink & <friends>".into());
    doc.page.set_orientation(Orientation::Landscape);
    doc.page.margins = Margins { top: 24.0, right: 36.0, bottom: 48.0, left: 60.0 };
    doc.page.reduce_to_fit = true;
    doc.rulers =
        Rulers { units: Units::Centimetres, divisions: 10, visible: false, snap: true, grid: true, grid_spacing: 37.5 };
    doc.palette = vec![Color::rgb(255, 0, 0), Color::rgba(0, 128, 255, 128), Color::WHITE];

    let red = Color::rgb(255, 0, 0);
    let mut thick = Style::default();
    thick.line.width = LineWidth::Width(4.5);
    thick.line.cap = LineCap::Square;
    thick.line.join = LineJoin::Bevel;
    thick.line.dash = Dash::DashDot;
    thick.line.start = LineEnd::Circle;
    thick.line.end = LineEnd::Arrow;
    thick.line.color = Color::rgb(0, 0, 128);
    doc.symbols.push(
        Symbol::new(SymbolKind::Line { p0: Point::new(10.0, 10.0), p1: Point::new(200.5, 40.25) }).with_style(thick),
    );

    let mut named = Symbol::new(rect(20.0, 60.0, 120.0, 110.0)).with_style(solid(red)).with_name("Red box");
    named.id = Some("box1".into());
    doc.symbols.push(named);

    let mut rr_style = solid(Color::rgba(0, 200, 0, 51));
    rr_style.line.visible = false;
    rr_style.line.color = Color::rgb(1, 2, 3);
    doc.symbols.push(
        Symbol::new(SymbolKind::Rect { rect: Rect::new(130.0, 60.0, 230.0, 110.0), rx: 12.0, ry: 8.0 })
            .with_style(rr_style),
    );

    let mut hatch = Style::default();
    hatch.fill = Fill::Hatch { style: HatchStyle::DiagonalCross, color: Color::rgb(0, 0, 255) };
    hatch.background = Background { color: Color::rgb(255, 255, 200), opaque: true };
    hatch.line.join = LineJoin::Miter;
    hatch.line.miter_limit = 4.0;
    doc.symbols.push(
        Symbol::new(SymbolKind::Ellipse { center: Point::new(300.0, 85.0), rx: 50.0, ry: 25.0 }).with_style(hatch),
    );

    let mut pat = Style::default();
    pat.fill = Fill::Pattern { bits: [0xaa, 0x55, 0xaa, 0x55, 0xff, 0x00, 0x81, 0x18], color: Color::rgb(128, 0, 0) };
    doc.symbols.push(
        Symbol::new(SymbolKind::Polyline {
            points: vec![Point::new(10.0, 150.0), Point::new(60.0, 130.0), Point::new(110.0, 170.0)],
            closed: true,
        })
        .with_style(pat),
    );
    doc.symbols.push(Symbol::new(SymbolKind::Polyline {
        points: vec![Point::new(130.0, 150.0), Point::new(160.0, 130.0), Point::new(190.0, 170.0)],
        closed: false,
    }));

    let mut path = BezPath::new();
    path.move_to((10.0, 200.0));
    path.curve_to((40.0, 180.0), (70.0, 220.0), (100.0, 200.0));
    path.quad_to((120.0, 180.0), (140.0, 200.0));
    path.close_path();
    path.move_to((50.0, 195.0));
    path.line_to((60.0, 205.0));
    path.close_path();
    let mut grad = Style::default();
    grad.fill = Fill::Gradient(Gradient {
        kind: GradientKind::Linear { start: Point::new(0.0, 0.0), end: Point::new(1.0, 0.5) },
        stops: vec![(0.0, Color::WHITE), (0.25, Color::rgba(255, 0, 255, 102)), (1.0, Color::BLACK)],
    });
    grad.fill_rule = FillRule::EvenOdd;
    doc.symbols.push(
        Symbol::new(SymbolKind::Curve(Curve {
            path,
            nodes: vec![NodeKind::Cusp, NodeKind::Smooth, NodeKind::Cusp, NodeKind::Cusp, NodeKind::Cusp],
            connected: true,
            chain: true,
        }))
        .with_style(grad),
    );

    let arc =
        EllipticArc { center: Point::new(300.0, 200.0), rx: 40.0, ry: 30.0, start_angle: -30.0, sweep_angle: 250.0 };
    let mut radial = Style::default();
    radial.fill = Fill::Gradient(Gradient {
        kind: GradientKind::Radial { center: Point::new(0.5, 0.5), radius: 0.5, focus: Point::new(0.25, 0.25) },
        stops: vec![(0.0, Color::rgb(255, 255, 0)), (1.0, Color::rgb(255, 64, 0))],
    });
    doc.symbols.push(Symbol::new(SymbolKind::Pie(arc)).with_style(radial));
    doc.symbols.push(Symbol::new(SymbolKind::Arc(EllipticArc { sweep_angle: -360.0, ..arc })));

    let mut free = BezPath::new();
    free.move_to((400.0, 200.0));
    free.curve_to((410.0, 190.0), (420.0, 210.0), (430.0, 200.0));
    let mut free_style = Style::default();
    free_style.line.dash = Dash::Custom(vec![3.0, 1.5]);
    free_style.line.start = LineEnd::OpenArrow;
    free_style.line.end = LineEnd::Square;
    doc.symbols.push(Symbol::new(SymbolKind::Freehand { path: free }).with_style(free_style));

    let mut text = Text::new(Point::new(400.0, 60.0), "Hello, <Draw> & \"friends\"\n  second line\n\nfourth");
    text.font = Font { family: "Times New Roman, serif".into(), size: 24.0, bold: true, italic: true, underline: true };
    text.align = TextAlign::Center;
    text.line_spacing = 1.5;
    doc.symbols.push(
        Symbol::new(SymbolKind::Text(text))
            .with_style(solid(Color::rgb(0, 0, 255)))
            .with_transform(Affine::rotate(0.5)),
    );

    let child_a = Symbol::new(rect(0.0, 0.0, 10.0, 10.0)).with_style(solid(Color::BLACK));
    let child_b = Symbol::new(rect(90.0, 0.0, 100.0, 10.0)).with_style(solid(Color::WHITE));
    let inner = Symbol::new(SymbolKind::Group(Group { children: vec![child_b], blend: None }))
        .with_transform(Affine::new([1.0, 0.0, 0.5, 1.0, 0.0, 0.0]));
    doc.symbols.push(
        Symbol::new(SymbolKind::Group(Group {
            children: vec![child_a, inner],
            blend: Some(Blend { steps: 12, reverse_points: true }),
        }))
        .with_transform(Affine::translate((50.0, 300.0)))
        .with_name("Blend 1"),
    );

    doc.symbols.push(Symbol::new(SymbolKind::Bitmap(Bitmap {
        rect: Rect::new(500.0, 300.0, 564.0, 348.0),
        href: "data:image/png;base64,iVBORw0KGgo=".into(),
    })));
    doc
}

#[test]
fn kitchen_sink_round_trips() {
    let doc = kitchen_sink();
    let svg = write_svg(&doc);
    let r = read_svg(&svg).expect("parse own output");
    assert!(r.warnings.is_empty(), "unexpected warnings: {:?}", r.warnings);
    let back = r.document;
    assert_eq!(back.symbols.len(), doc.symbols.len());
    for (i, (a, b)) in doc.symbols.iter().zip(&back.symbols).enumerate() {
        assert_symbol_eq(a, b, &format!("symbol {i}"));
    }
    assert_eq!(back.title, doc.title);
    assert_eq!(back.rulers, doc.rulers);
    assert_eq!(back.palette, doc.palette);
    assert_eq!(back.page.reduce_to_fit, doc.page.reduce_to_fit);
    assert_eq!(back.page.margins, doc.page.margins);
    assert!((back.page.width - doc.page.width).abs() < 1e-3);
    assert!((back.page.height - doc.page.height).abs() < 1e-3);
    // And writing again gives identical bytes.
    assert_eq!(write_svg(&back), svg);
}

fn assert_symbol_eq(a: &Symbol, b: &Symbol, ctx: &str) {
    let close = |x: f64, y: f64| (x - y).abs() < 1e-5;
    let ac = a.transform.as_coeffs();
    let bc = b.transform.as_coeffs();
    assert!(ac.iter().zip(bc.iter()).all(|(x, y)| close(*x, *y)), "{ctx}: transform {ac:?} vs {bc:?}");
    assert_eq!(a.id, b.id, "{ctx}");
    assert_eq!(a.name, b.name, "{ctx}");
    assert_eq!(a.style.line, b.style.line, "{ctx}: line");
    assert_eq!(a.style.fill_rule, b.style.fill_rule, "{ctx}");
    match (&a.style.fill, &b.style.fill) {
        (Fill::Gradient(ga), Fill::Gradient(gb)) => {
            assert_eq!(ga.stops.len(), gb.stops.len());
            for (sa, sb) in ga.stops.iter().zip(&gb.stops) {
                assert!(close(sa.0, sb.0) && sa.1 == sb.1, "{ctx}: stops {:?} vs {:?}", ga.stops, gb.stops);
            }
            assert_eq!(ga.kind, gb.kind, "{ctx}");
        }
        (fa, fb) => assert_eq!(fa, fb, "{ctx}: fill"),
    }
    if matches!(a.style.fill, Fill::Hatch { .. } | Fill::Pattern { .. }) || a.style.background.opaque {
        assert_eq!(a.style.background, b.style.background, "{ctx}");
    }
    match (&a.kind, &b.kind) {
        (SymbolKind::Group(ga), SymbolKind::Group(gb)) => {
            assert_eq!(ga.blend, gb.blend, "{ctx}");
            assert_eq!(ga.children.len(), gb.children.len(), "{ctx}");
            for (i, (x, y)) in ga.children.iter().zip(&gb.children).enumerate() {
                assert_symbol_eq(x, y, &format!("{ctx}.{i}"));
            }
        }
        (ka, kb) => assert_eq!(ka, kb, "{ctx}: kind"),
    }
}

#[test]
fn draw_defaults_survive() {
    let mut doc = Document::new();
    doc.symbols.push(Symbol::new(rect(0.0, 0.0, 10.0, 10.0)));
    let back = read_svg(&write_svg(&doc)).unwrap().document;
    assert_eq!(back, doc);
    let s = &back.symbols[0].style;
    assert_eq!(s.line.width, LineWidth::Hairline);
    assert_eq!(s.line.cap, LineCap::Round);
    assert_eq!(s.line.miter_limit, DRAW_MITER_LIMIT);
    assert_eq!(s.fill, Fill::None);
}

#[test]
fn a4_cm_page_is_stable() {
    let mut doc = Document::new();
    let (_, w, h) = PAGE_SIZES.iter().find(|p| p.0 == "A4").copied().unwrap();
    doc.page.width = w;
    doc.page.height = h;
    doc.rulers.units = Units::Centimetres;
    doc.symbols.push(Symbol::new(rect(0.0, 0.0, 10.0, 10.0)));
    let svg = write_svg(&doc);
    assert!(svg.contains("width=\"21cm\" height=\"29.7cm\""), "{svg}");
    let back = read_svg(&svg).unwrap().document;
    // No stray scale from rounding the page size.
    assert_eq!(back.symbols[0].transform, Affine::IDENTITY);
    assert_eq!(write_svg(&back), svg);
}

#[test]
fn output_is_plain_svg() {
    let svg = write_svg(&kitchen_sink());
    // Sanity: elements other programs need are there.
    for needle in [
        "<line ",
        "<rect ",
        "<ellipse ",
        "<polygon ",
        "<polyline ",
        "<path ",
        "<text ",
        "<tspan ",
        "<g ",
        "<image ",
        "<linearGradient",
        "<radialGradient",
        "<pattern",
        "<marker",
        "vector-effect=\"non-scaling-stroke\"",
        "&lt;Draw&gt; &amp; \"friends\"",
    ] {
        assert!(svg.contains(needle), "missing {needle}");
    }
    // 13 top-level symbols plus 3 inside the blend group.
    assert_eq!(read_svg(&svg).unwrap().document.symbol_count(), 16);
}

#[test]
fn rejects_non_svg_and_bad_xml() {
    assert!(matches!(read_svg("<html/>"), Err(ReadError::NotSvg(_))));
    assert!(matches!(read_svg("<svg><rect></svg>"), Err(ReadError::Xml(_))));
    assert!(matches!(read_svg(""), Err(ReadError::Xml(_))));
}

#[test]
fn wrapped_and_path_text_round_trip() {
    let mut doc = Document::new();
    let mut wrapped = Text::new(Point::new(50.0, 60.0), "A paragraph that wraps\nSecond paragraph");
    wrapped.wrap_width = Some(120.0);
    wrapped.line_spacing = 1.5;
    let mut on_path = Text::new(Point::new(0.0, 0.0), "Along the curve");
    let mut p = BezPath::new();
    p.move_to((10.0, 200.0));
    p.curve_to((60.0, 120.0), (160.0, 120.0), (210.0, 200.0));
    on_path.path = Some(p);
    on_path.align = TextAlign::Center;
    on_path.origin = Point::new(10.0, 200.0);
    for t in [wrapped, on_path] {
        doc.symbols.push(Symbol::new(SymbolKind::Text(t)).with_style(solid(Color::BLACK)));
    }
    let svg = write_svg(&doc);
    assert!(svg.contains("draw:wrap-width=\"120\""), "{svg}");
    assert!(
        svg.contains("<textPath xlink:href=\"#dc-textpath-1\" startOffset=\"50%\">Along the curve</textPath>"),
        "{svg}"
    );
    let r = read_svg(&svg).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert_eq!(r.document.symbols, doc.symbols);
}

#[test]
fn soft_line_breaks_rejoin_paragraphs() {
    // What the writer produces when a text engine has wrapped a paragraph.
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:draw="urn:drawclone:svg:1" draw:version="1"
        width="8.5in" height="11in" viewBox="0 0 816 1056">
      <text x="10" y="20" font-size="16" draw:wrap-width="80" xml:space="preserve"><tspan x="10" y="20">one two</tspan><tspan x="10" y="39.2" draw:soft="true">three</tspan><tspan x="10" y="58.4">next</tspan></text>
    </svg>"##;
    let d = read_svg(svg).unwrap().document;
    match &d.symbols[0].kind {
        SymbolKind::Text(t) => {
            assert_eq!(t.lines, vec!["one two three", "next"]);
            assert_eq!(t.wrap_width, Some(80.0));
        }
        k => panic!("{k:?}"),
    }
}

#[test]
fn inkscape_text_path_opens() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="200" height="100">
      <path id="arc" d="M 10 80 Q 100 0 190 80" fill="none" stroke="gray" transform="translate(0 5)"/>
      <text font-size="12"><textPath xlink:href="#arc">Curvy words</textPath></text>
    </svg>"##;
    let r = read_svg(svg).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let t = match &r.document.symbols[1].kind {
        SymbolKind::Text(t) => t.clone(),
        k => panic!("{k:?}"),
    };
    assert_eq!(t.lines, vec!["Curvy words"]);
    let p = t.path.expect("path");
    // The referenced path's transform is applied.
    assert_eq!(p.elements()[0], rgdraw_core::kurbo::PathEl::MoveTo(Point::new(10.0, 85.0)));
}
