//! Opening plain SVG written by other programs.

use rgdraw_core::kurbo::{Affine, Point, Rect};
use rgdraw_core::model::*;
use rgdraw_core::svg::read_svg;
use rgdraw_core::Color;

fn leaves(doc: &Document) -> Vec<(Affine, Symbol)> {
    fn go(list: &[Symbol], t: Affine, out: &mut Vec<(Affine, Symbol)>) {
        for s in list {
            let tt = t * s.transform;
            if let SymbolKind::Group(g) = &s.kind {
                go(&g.children, tt, out);
            } else {
                out.push((tt, s.clone()));
            }
        }
    }
    let mut out = Vec::new();
    go(&doc.symbols, Affine::IDENTITY, &mut out);
    out
}

#[test]
fn inkscape_style_file() {
    let svg = r##"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<!-- Created with Inkscape -->
<svg width="210mm" height="297mm" viewBox="0 0 210 297" version="1.1" id="svg1"
   xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"
   xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd"
   xmlns="http://www.w3.org/2000/svg" xmlns:svg="http://www.w3.org/2000/svg">
  <sodipodi:namedview id="namedview1" pagecolor="#ffffff"/>
  <defs id="defs1">
    <linearGradient id="lg1" inkscape:collect="always">
      <stop style="stop-color:#ff0000;stop-opacity:1;" offset="0" id="stop1"/>
      <stop style="stop-color:#0000ff;stop-opacity:0.5;" offset="1" id="stop2"/>
    </linearGradient>
    <linearGradient xlink:href="#lg1" id="lg2" x1="10" y1="20" x2="60" y2="20"
       gradientUnits="userSpaceOnUse" xmlns:xlink="http://www.w3.org/1999/xlink"/>
  </defs>
  <g inkscape:label="Layer 1" inkscape:groupmode="layer" id="layer1">
    <rect style="fill:url(#lg2);stroke:#000000;stroke-width:0.5;stroke-linejoin:round"
       id="rect1" width="50" height="30" x="10" y="20" ry="5"/>
    <path style="fill:none;stroke:#008000;stroke-width:1;stroke-dasharray:2,1"
       d="m 100,100 c 10,-10 20,10 30,0 z" id="path1"/>
    <text xml:space="preserve" style="font-size:10.5833px;font-family:'DejaVu Sans';fill:#333333"
       x="20" y="80" id="text1"><tspan sodipodi:role="line" id="tspan1" x="20" y="80">Line one</tspan><tspan
         sodipodi:role="line" x="20" y="93.229164" id="tspan2">Line two</tspan></text>
  </g>
</svg>"##;
    let r = read_svg(svg).unwrap();
    let doc = &r.document;
    assert!((doc.page.width - 210.0 * 96.0 / 25.4).abs() < 1e-6);
    assert_eq!(doc.rulers.units, Units::Centimetres);
    assert_eq!(doc.rulers.divisions, 10);
    let l = leaves(doc);
    assert_eq!(l.len(), 3);
    assert_eq!(doc.symbols[0].name.as_deref(), Some("Layer 1"));

    // mm viewBox scaled to px.
    let (t, rect) = &l[0];
    let b = rect.bounds(Affine::IDENTITY).unwrap();
    let pb = t.transform_rect_bbox(b);
    let mm = 96.0 / 25.4;
    assert!((pb.x0 - 10.0 * mm).abs() < 1e-6 && (pb.width() - 50.0 * mm).abs() < 1e-6);
    match &rect.kind {
        SymbolKind::Rect { rx, ry, .. } => assert_eq!((*rx, *ry), (5.0, 5.0)),
        k => panic!("{k:?}"),
    }
    assert_eq!(rect.style.line.join, LineJoin::Round);
    assert_eq!(rect.style.line.width, LineWidth::Width(0.5));
    // userSpaceOnUse gradient from x=10..60 over a rect at x=10..60: 0..1 in bbox units.
    match &rect.style.fill {
        Fill::Gradient(g) => {
            assert_eq!(g.kind, GradientKind::Linear { start: Point::new(0.0, 0.0), end: Point::new(1.0, 0.0) });
            assert_eq!(g.stops[0].1, Color::rgb(255, 0, 0));
            assert_eq!(g.stops[1].1, Color::rgba(0, 0, 255, 128));
        }
        f => panic!("{f:?}"),
    }

    let (_, path) = &l[1];
    assert_eq!(path.style.fill, Fill::None);
    assert_eq!(path.style.line.dash, Dash::Custom(vec![2.0, 1.0]));
    assert!(matches!(path.kind, SymbolKind::Curve(_)));

    let (_, text) = &l[2];
    match &text.kind {
        SymbolKind::Text(t) => {
            assert_eq!(t.lines, vec!["Line one", "Line two"]);
            assert_eq!(t.font.family, "'DejaVu Sans'");
            assert!((t.line_spacing - 1.25).abs() < 1e-3, "{}", t.line_spacing);
        }
        k => panic!("{k:?}"),
    }
    assert_eq!(text.style.fill, Fill::Solid(Color::rgb(0x33, 0x33, 0x33)));
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
}

#[test]
fn illustrator_style_classes_and_doctype() {
    let svg = r##"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">
<svg version="1.1" id="Layer_1" xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"
     x="0px" y="0px" viewBox="0 0 200 100" style="enable-background:new 0 0 200 100;" xml:space="preserve">
<style type="text/css">
  .st0{fill:#E6332A;}
  .st1{fill:none;stroke:#1D1D1B;stroke-width:3;stroke-miterlimit:10;}
  .st2{font-family:'MyriadPro-Regular';}
  .st3{font-size:12px;}
</style>
<circle class="st0" cx="50" cy="50" r="40"/>
<polyline class="st1" points="100,90 150,10 190,90 "/>
<text transform="matrix(1 0 0 1 20 95)" class="st2 st3">Hi there</text>
<rect x="0" y="0" width="10" height="10" class="st0" style="fill:blue" fill="green"/>
</svg>"##;
    let r = read_svg(svg).unwrap();
    let doc = &r.document;
    // No width/height: page is the viewBox in px.
    assert_eq!((doc.page.width, doc.page.height), (200.0, 100.0));
    assert_eq!(doc.symbols.len(), 4);
    assert_eq!(doc.symbols[0].style.fill, Fill::Solid(Color::rgb(0xe6, 0x33, 0x2a)));
    assert_eq!(doc.symbols[0].kind, SymbolKind::Ellipse { center: Point::new(50.0, 50.0), rx: 40.0, ry: 40.0 });
    let pl = &doc.symbols[1].style;
    assert_eq!(pl.fill, Fill::None);
    assert_eq!(pl.line.width, LineWidth::Width(3.0));
    assert_eq!(pl.line.miter_limit, 10.0);
    assert_eq!(pl.line.cap, LineCap::Flat);
    match &doc.symbols[2].kind {
        SymbolKind::Text(t) => {
            assert_eq!(t.lines, vec!["Hi there"]);
            assert_eq!(t.font.size, 12.0);
            assert_eq!(t.origin, Point::new(0.0, 0.0));
        }
        k => panic!("{k:?}"),
    }
    assert_eq!(doc.symbols[2].transform, Affine::translate((20.0, 95.0)));
    // style attribute beats class beats presentation attribute.
    assert_eq!(doc.symbols[3].style.fill, Fill::Solid(Color::rgb(0, 0, 255)));
}

#[test]
fn use_symbol_nested_svg_and_inheritance() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"
        width="4in" height="2in" viewBox="0 0 400 200">
      <defs>
        <symbol id="star" viewBox="0 0 10 10"><polygon points="5,0 10,10 0,10"/></symbol>
        <circle id="dot" r="2"/>
      </defs>
      <g fill="red" stroke="black" opacity="0.5">
        <use xlink:href="#star" x="100" y="50" width="20" height="20"/>
        <use href="#dot" x="5" y="6" fill="blue"/>
      </g>
      <svg x="300" y="0" width="100" height="100" viewBox="0 0 10 10">
        <rect width="10" height="10" fill="currentColor" color="#00ff00"/>
      </svg>
      <rect width="5" height="5" display="none"/>
      <g visibility="hidden"><rect width="5" height="5"/></g>
      <use href="#nowhere"/>
    </svg>"##;
    let r = read_svg(svg).unwrap();
    let l = leaves(&r.document);
    assert_eq!(l.len(), 3, "{:#?}", l);
    // 4in wide page with a 400 unit viewBox: 0.96 px per unit.
    let k = 0.96;
    let (t, star) = &l[0];
    let b = t.transform_rect_bbox(star.bounds(Affine::IDENTITY).unwrap());
    assert!((b.x0 - 100.0 * k).abs() < 1e-9 && (b.width() - 20.0 * k).abs() < 1e-9, "{b:?}");
    assert_eq!(star.style.fill, Fill::Solid(Color::rgba(255, 0, 0, 128)));
    assert!(star.style.line.visible);
    let (t, dot) = &l[1];
    assert_eq!(dot.style.fill, Fill::Solid(Color::rgba(0, 0, 255, 128)));
    assert!(((*t * Point::ORIGIN) - Point::new(5.0 * k, 6.0 * k)).hypot() < 1e-9);
    let (t, green) = &l[2];
    assert_eq!(green.style.fill, Fill::Solid(Color::rgb(0, 255, 0)));
    let b = t.transform_rect_bbox(green.bounds(Affine::IDENTITY).unwrap());
    let want = Rect::new(288.0, 0.0, 384.0, 96.0);
    assert!((b.x0 - want.x0).abs() < 1e-9 && (b.x1 - want.x1).abs() < 1e-9 && (b.y1 - want.y1).abs() < 1e-9, "{b:?}");
    assert!(r.warnings.iter().any(|w| w.contains("#nowhere")), "{:?}", r.warnings);
}

#[test]
fn hand_written_without_namespace_and_odd_values() {
    // No xmlns, percentages, named colours, rgb(), arcs, a bad path tail.
    let svg = r#"<svg width="300" height="150">
        <rect x="10%" y="10%" width="50%" height="20" fill="rgb(10,20,30)" stroke="none"/>
        <path d="M10 100 A 20 20 0 0 1 50 100 L 60 100 oops" stroke="tomato" stroke-dasharray="4" />
        <ellipse cx="0" cy="0" rx="0" ry="10"/>
        <foreignObject width="10" height="10"/>
        <line x1="0" y1="0" x2="10" y2="10" stroke="black" marker-end="url(#m)"/>
    </svg>"#;
    let r = read_svg(svg).unwrap();
    let d = &r.document;
    assert_eq!(d.symbols.len(), 3);
    assert_eq!(d.symbols[0].kind, SymbolKind::Rect { rect: Rect::new(30.0, 15.0, 180.0, 35.0), rx: 0.0, ry: 0.0 });
    assert!(!d.symbols[0].style.line.visible);
    assert_eq!(d.symbols[1].style.line.dash, Dash::Custom(vec![4.0, 4.0]));
    assert_eq!(d.symbols[1].style.line.color, Color::rgb(255, 99, 71));
    assert_eq!(r.warnings.len(), 3, "{:?}", r.warnings);
}
