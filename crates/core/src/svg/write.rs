//! Document -> SVG text.
//!
//! The output is plain SVG 1.1 (plus `vector-effect`) that browsers, Inkscape and
//! Illustrator display correctly. Draw-specific settings ride along as attributes
//! in the `draw:` namespace, which other programs ignore.

use super::{fmt_coef, fmt_num, NS_DRAW, NS_SVG, NS_XLINK};
use crate::color::Color;
use crate::model::*;
use kurbo::{Affine, BezPath, PathEl};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Serialise a document as a standalone SVG file.
pub fn write_svg(doc: &Document) -> String {
    write_svg_impl(doc, None)
}

/// As [`write_svg`], but with the root `width` and `height` given in points
/// (1/72 inch) as plain numbers. For converters that assume 72 units per inch
/// (the PDF export); not for saving drawings.
pub fn write_svg_points(doc: &Document) -> String {
    write_svg_impl(doc, Some(72.0 / PX_PER_INCH))
}

fn write_svg_impl(doc: &Document, points: Option<f64>) -> String {
    let mut w = Writer::default();
    let mut body = String::new();
    for s in &doc.symbols {
        w.symbol(&mut body, s, 1);
    }

    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let units = doc.rulers.units;
    let k = units.px_per_unit();
    let m = &doc.page.margins;
    let (size_w, size_h, size_u) = match points {
        Some(pt) => (fmt_page(doc.page.width * pt), fmt_page(doc.page.height * pt), ""),
        None => (fmt_page(doc.page.width / k), fmt_page(doc.page.height / k), units.suffix()),
    };
    let _ = write!(
        out,
        "<svg xmlns=\"{NS_SVG}\" xmlns:xlink=\"{NS_XLINK}\" xmlns:draw=\"{NS_DRAW}\"\n     \
         width=\"{size_w}{size_u}\" height=\"{size_h}{size_u}\" viewBox=\"0 0 {} {}\"\n     \
         draw:version=\"1\" draw:units=\"{u}\" draw:ruler-divisions=\"{}\" draw:rulers=\"{}\" \
         draw:snap=\"{}\" draw:grid=\"{}\" draw:grid-spacing=\"{}\"\n     draw:margins=\"{} {} {} {}\" draw:reduce-to-fit=\"{}\">\n",
        fmt_num(doc.page.width),
        fmt_num(doc.page.height),
        doc.rulers.divisions,
        doc.rulers.visible,
        doc.rulers.snap,
        doc.rulers.grid,
        fmt_num(doc.rulers.grid_spacing),
        fmt_num(m.top),
        fmt_num(m.right),
        fmt_num(m.bottom),
        fmt_num(m.left),
        doc.page.reduce_to_fit,
        u = units.suffix(),
    );
    if let Some(t) = &doc.title {
        let _ = writeln!(out, "  <title>{}</title>", esc(t));
    }
    if !doc.palette.is_empty() {
        out.push_str("  <metadata>\n    <draw:palette>\n");
        for c in &doc.palette {
            let _ = writeln!(out, "      <draw:color value=\"{c}\"/>");
        }
        out.push_str("    </draw:palette>\n  </metadata>\n");
    }
    if !w.defs.is_empty() {
        out.push_str("  <defs>\n");
        for d in w.defs.values() {
            out.push_str(d);
        }
        out.push_str("  </defs>\n");
    }
    out.push_str(&body);
    out.push_str("</svg>\n");
    out
}

/// Page sizes are written with 4 decimals so e.g. 29.7cm survives exactly.
fn fmt_page(v: f64) -> String {
    let s = format!("{:.4}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}

#[derive(Default)]
struct Writer {
    /// id -> definition; BTreeMap keeps output deterministic.
    defs: BTreeMap<String, String>,
    gradient_count: usize,
    text_path_count: usize,
}

impl Writer {
    fn symbol(&mut self, out: &mut String, s: &Symbol, depth: usize) {
        let ind = "  ".repeat(depth);
        let mut a = Attrs::default();
        if let Some(id) = &s.id {
            a.push("id", id);
        }
        if let Some(n) = &s.name {
            a.push("draw:name", n);
        }
        if s.transform != Affine::IDENTITY {
            a.push("transform", &fmt_transform(s.transform));
        }

        match &s.kind {
            SymbolKind::Group(g) => {
                if let Some(b) = g.blend {
                    a.push("draw:blend-steps", &b.steps.to_string());
                    a.push("draw:blend-reverse", &b.reverse_points.to_string());
                }
                let _ = writeln!(out, "{ind}<g{}>", a.0);
                for c in &g.children {
                    self.symbol(out, c, depth + 1);
                }
                let _ = writeln!(out, "{ind}</g>");
                return;
            }
            SymbolKind::Bitmap(b) => {
                let r = b.rect;
                a.push("x", &fmt_num(r.x0));
                a.push("y", &fmt_num(r.y0));
                a.push("width", &fmt_num(r.width()));
                a.push("height", &fmt_num(r.height()));
                a.push("preserveAspectRatio", "none");
                a.push("xlink:href", &b.href);
                let _ = writeln!(out, "{ind}<image{}/>", a.0);
                return;
            }
            SymbolKind::Text(t) => {
                self.text(out, &ind, t, &s.style, a);
                return;
            }
            _ => {}
        }

        let tag = match &s.kind {
            SymbolKind::Line { p0, p1 } => {
                a.push("x1", &fmt_num(p0.x));
                a.push("y1", &fmt_num(p0.y));
                a.push("x2", &fmt_num(p1.x));
                a.push("y2", &fmt_num(p1.y));
                "line"
            }
            SymbolKind::Rect { rect, rx, ry } => {
                let r = rect.abs();
                a.push("x", &fmt_num(r.x0));
                a.push("y", &fmt_num(r.y0));
                a.push("width", &fmt_num(r.width()));
                a.push("height", &fmt_num(r.height()));
                if *rx > 0.0 || *ry > 0.0 {
                    a.push("rx", &fmt_num(*rx));
                    a.push("ry", &fmt_num(*ry));
                }
                "rect"
            }
            SymbolKind::Ellipse { center, rx, ry } => {
                a.push("cx", &fmt_num(center.x));
                a.push("cy", &fmt_num(center.y));
                a.push("rx", &fmt_num(*rx));
                a.push("ry", &fmt_num(*ry));
                "ellipse"
            }
            SymbolKind::Polyline { points, closed } => {
                let pts: Vec<String> = points.iter().map(|p| format!("{},{}", fmt_num(p.x), fmt_num(p.y))).collect();
                a.push("points", &pts.join(" "));
                if *closed {
                    "polygon"
                } else {
                    "polyline"
                }
            }
            SymbolKind::Curve(c) => {
                a.push("d", &path_d(&c.path));
                if !c.nodes.is_empty() {
                    let n: String = c.nodes.iter().map(|k| if *k == NodeKind::Smooth { 's' } else { 'c' }).collect();
                    a.push("draw:nodes", &n);
                }
                if c.connected {
                    a.push("draw:connected", "true");
                }
                if c.chain {
                    a.push("draw:chain", "true");
                }
                "path"
            }
            SymbolKind::Freehand { path } => {
                a.push("draw:kind", "freehand");
                a.push("d", &path_d(path));
                "path"
            }
            SymbolKind::Pie(arc) | SymbolKind::Arc(arc) => {
                let pie = matches!(s.kind, SymbolKind::Pie(_));
                a.push("draw:kind", if pie { "pie" } else { "arc" });
                a.push("draw:cx", &fmt_num(arc.center.x));
                a.push("draw:cy", &fmt_num(arc.center.y));
                a.push("draw:rx", &fmt_num(arc.rx));
                a.push("draw:ry", &fmt_num(arc.ry));
                a.push("draw:start", &fmt_num(arc.start_angle));
                a.push("draw:sweep", &fmt_num(arc.sweep_angle));
                a.push("d", &arc_d(arc, pie));
                "path"
            }
            SymbolKind::Group(_) | SymbolKind::Bitmap(_) | SymbolKind::Text(_) => unreachable!(),
        };
        self.style(&mut a, &s.style, !matches!(s.kind, SymbolKind::Line { .. }));
        let _ = writeln!(out, "{ind}<{tag}{}/>", a.0);
    }

    fn text(&mut self, out: &mut String, ind: &str, t: &Text, style: &Style, mut a: Attrs) {
        // Text on a path gets no x/y: browsers would add x to the distance along the path.
        if t.path.is_none() {
            a.push("x", &fmt_num(t.origin.x));
            a.push("y", &fmt_num(t.origin.y));
        }
        a.push("font-family", &t.font.family);
        a.push("font-size", &fmt_num(t.font.size));
        if t.font.bold {
            a.push("font-weight", "bold");
        }
        if t.font.italic {
            a.push("font-style", "italic");
        }
        if t.font.underline {
            a.push("text-decoration", "underline");
        }
        match t.align {
            TextAlign::Left => {}
            TextAlign::Center => a.push("text-anchor", "middle"),
            TextAlign::Right => a.push("text-anchor", "end"),
        }
        if t.line_spacing != 1.2 {
            a.push("draw:line-spacing", &fmt_num(t.line_spacing));
        }
        if let Some(w) = t.wrap_width {
            a.push("draw:wrap-width", &fmt_num(w));
        }
        self.fill(&mut a, style);
        // Text normally has no outline: the line style only matters if someone set a
        // non-default visible one. The reader maps "no stroke" back to the default.
        if Text::outlined(style) {
            self.stroke(&mut a, &style.line);
        }
        a.push("xml:space", "preserve");
        let _ = write!(out, "{ind}<text{}>", a.0);
        if let Some(path) = &t.path {
            // Text on a curve: standard <textPath>; the path lives in <defs>.
            self.text_path_count += 1;
            let id = format!("dc-textpath-{}", self.text_path_count);
            self.defs.insert(id.clone(), format!("    <path id=\"{id}\" d=\"{}\"/>\n", path_d(path)));
            let offset = match t.align {
                TextAlign::Left => "0",
                TextAlign::Center => "50%",
                TextAlign::Right => "100%",
            };
            let _ =
                write!(out, "<textPath xlink:href=\"#{id}\" startOffset=\"{offset}\">{}</textPath>", esc(&t.joined()));
        } else {
            // One <tspan> per line as it appears after wrapping, so other programs show
            // the same line breaks. Wrapped continuation lines are marked soft.
            let mut prev = None;
            for (i, (para, line)) in t.visual_lines().iter().enumerate() {
                let y = t.origin.y + i as f64 * t.line_height();
                let soft = if prev == Some(*para) { " draw:soft=\"true\"" } else { "" };
                prev = Some(*para);
                let _ = write!(
                    out,
                    "<tspan x=\"{}\" y=\"{}\"{soft}>{}</tspan>",
                    fmt_num(t.origin.x),
                    fmt_num(y),
                    esc(line)
                );
            }
        }
        out.push_str("</text>\n");
    }

    fn style(&mut self, a: &mut Attrs, st: &Style, fillable: bool) {
        if fillable {
            self.fill(a, st);
            if st.fill_rule == FillRule::EvenOdd {
                a.push("fill-rule", "evenodd");
            }
        }
        self.stroke(a, &st.line);
        let bg = st.background;
        if bg.color != Color::WHITE || bg.opaque {
            a.push("draw:background", &bg.color.to_string());
            a.push("draw:background-opaque", &bg.opaque.to_string());
        }
    }

    fn fill(&mut self, a: &mut Attrs, st: &Style) {
        match &st.fill {
            Fill::None => a.push("fill", "none"),
            Fill::Solid(c) => push_color(a, "fill", *c),
            Fill::Hatch { style, color } => {
                let id = self.hatch_def(*style, *color, st.background);
                a.push("fill", &format!("url(#{id})"));
                a.push("draw:fill", "hatch");
                a.push("draw:hatch", style.keyword());
                a.push("draw:fill-color", &color.to_string());
            }
            Fill::Pattern { bits, color } => {
                let id = self.pattern_def(bits, *color, st.background);
                a.push("fill", &format!("url(#{id})"));
                a.push("draw:fill", "pattern");
                a.push("draw:pattern", &bits.iter().map(|b| format!("{b:02x}")).collect::<String>());
                a.push("draw:fill-color", &color.to_string());
            }
            Fill::Gradient(g) => {
                let id = self.gradient_def(g);
                a.push("fill", &format!("url(#{id})"));
            }
        }
    }

    fn stroke(&mut self, a: &mut Attrs, l: &LineStyle) {
        if !l.visible {
            a.push("stroke", "none");
            a.push("draw:line-color", &l.color.to_string());
        } else {
            push_color(a, "stroke", l.color);
        }
        match l.width {
            LineWidth::Hairline => {
                a.push("stroke-width", "1");
                a.push("vector-effect", "non-scaling-stroke");
            }
            LineWidth::Width(w) => a.push("stroke-width", &fmt_num(w)),
        }
        if let Some(arr) = l.dash.array(l.width.nominal()) {
            let s: Vec<String> = arr.iter().map(|v| fmt_num(*v)).collect();
            a.push("stroke-dasharray", &s.join(" "));
            if let Some(k) = l.dash.keyword() {
                a.push("draw:dash", k);
            }
        }
        match l.cap {
            LineCap::Flat => {}
            LineCap::Round => a.push("stroke-linecap", "round"),
            LineCap::Square => a.push("stroke-linecap", "square"),
        }
        match l.join {
            LineJoin::Miter => {}
            LineJoin::Round => a.push("stroke-linejoin", "round"),
            LineJoin::Bevel => a.push("stroke-linejoin", "bevel"),
        }
        if l.miter_limit != 4.0 {
            a.push("stroke-miterlimit", &fmt_num(l.miter_limit));
        }
        for (end, is_start) in [(l.start, true), (l.end, false)] {
            if end != LineEnd::None {
                let id = self.marker_def(end, is_start, l.color);
                a.push(if is_start { "marker-start" } else { "marker-end" }, &format!("url(#{id})"));
                a.push(if is_start { "draw:start" } else { "draw:end" }, end.keyword());
            }
        }
    }

    fn gradient_def(&mut self, g: &Gradient) -> String {
        self.gradient_count += 1;
        let id = format!("dc-grad-{}", self.gradient_count);
        let mut s = String::new();
        let (tag, geo) = match g.kind {
            GradientKind::Linear { start, end } => (
                "linearGradient",
                format!(
                    " x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"",
                    fmt_coef(start.x),
                    fmt_coef(start.y),
                    fmt_coef(end.x),
                    fmt_coef(end.y)
                ),
            ),
            GradientKind::Radial { center, radius, focus } => (
                "radialGradient",
                format!(
                    " cx=\"{}\" cy=\"{}\" r=\"{}\" fx=\"{}\" fy=\"{}\"",
                    fmt_coef(center.x),
                    fmt_coef(center.y),
                    fmt_coef(radius),
                    fmt_coef(focus.x),
                    fmt_coef(focus.y)
                ),
            ),
        };
        let _ = writeln!(s, "    <{tag} id=\"{id}\"{geo}>");
        for (off, c) in &g.stops {
            let op = if c.is_opaque() { String::new() } else { format!(" stop-opacity=\"{}\"", fmt_coef(c.opacity())) };
            let _ = writeln!(s, "      <stop offset=\"{}\" stop-color=\"{}\"{op}/>", fmt_coef(*off), c.to_hex());
        }
        let _ = writeln!(s, "    </{tag}>");
        self.defs.insert(id.clone(), s);
        id
    }

    fn hatch_def(&mut self, h: HatchStyle, c: Color, bg: Background) -> String {
        let id = format!("dc-hatch-{}-{}{}", h.keyword(), hexa(c), bg_key(bg));
        if !self.defs.contains_key(&id) {
            let t = HatchStyle::TILE;
            let mut d = String::new();
            for (p0, p1) in h.tile_segments() {
                let _ = write!(d, "M{},{}L{},{}", fmt_num(p0.x), fmt_num(p0.y), fmt_num(p1.x), fmt_num(p1.y));
            }
            let mut s =
                format!("    <pattern id=\"{id}\" width=\"{t}\" height=\"{t}\" patternUnits=\"userSpaceOnUse\">");
            s.push_str(&bg_rect(bg, t));
            let mut a = Attrs::default();
            a.push("d", &d);
            a.push("fill", "none");
            push_color(&mut a, "stroke", c);
            a.push("stroke-width", "1");
            let _ = writeln!(s, "<path{}/></pattern>", a.0);
            self.defs.insert(id.clone(), s);
        }
        id
    }

    fn pattern_def(&mut self, bits: &[u8; 8], c: Color, bg: Background) -> String {
        let key: String = bits.iter().map(|b| format!("{b:02x}")).collect();
        let id = format!("dc-pattern-{key}-{}{}", hexa(c), bg_key(bg));
        if !self.defs.contains_key(&id) {
            let mut d = String::new();
            for (y, row) in bits.iter().enumerate() {
                let mut x = 0;
                while x < 8 {
                    if row & (0x80 >> x) != 0 {
                        let start = x;
                        while x < 8 && row & (0x80 >> x) != 0 {
                            x += 1;
                        }
                        let _ = write!(d, "M{start},{y}h{}v1h-{}z", x - start, x - start);
                    } else {
                        x += 1;
                    }
                }
            }
            let mut s = "    <pattern id=\"".to_string();
            let _ = write!(s, "{id}\" width=\"8\" height=\"8\" patternUnits=\"userSpaceOnUse\">");
            s.push_str(&bg_rect(bg, 8.0));
            if !d.is_empty() {
                let mut a = Attrs::default();
                a.push("d", &d);
                push_color(&mut a, "fill", c);
                let _ = write!(s, "<path{}/>", a.0);
            }
            s.push_str("</pattern>\n");
            self.defs.insert(id.clone(), s);
        }
        id
    }

    fn marker_def(&mut self, end: LineEnd, is_start: bool, c: Color) -> String {
        let id = format!("dc-{}-{}-{}", end.keyword(), if is_start { "start" } else { "end" }, hexa(c));
        if !self.defs.contains_key(&id) {
            let col = c.to_hex();
            let op = if c.is_opaque() { String::new() } else { format!(" opacity=\"{}\"", fmt_coef(c.opacity())) };
            // Shapes live in a 10x10 box; markers are 4 line widths across.
            let (shape, ref_x) = match (end, is_start) {
                (LineEnd::Arrow, false) => (format!("<path d=\"M0,0L10,5L0,10z\" fill=\"{col}\"/>"), 9.0),
                (LineEnd::Arrow, true) => (format!("<path d=\"M10,0L0,5L10,10z\" fill=\"{col}\"/>"), 1.0),
                (LineEnd::OpenArrow, false) => {
                    (format!("<path d=\"M1,1L9,5L1,9\" fill=\"none\" stroke=\"{col}\" stroke-width=\"1.5\"/>"), 9.0)
                }
                (LineEnd::OpenArrow, true) => {
                    (format!("<path d=\"M9,1L1,5L9,9\" fill=\"none\" stroke=\"{col}\" stroke-width=\"1.5\"/>"), 1.0)
                }
                (LineEnd::Circle, _) => (format!("<circle cx=\"5\" cy=\"5\" r=\"4\" fill=\"{col}\"/>"), 5.0),
                (LineEnd::Square, _) => {
                    (format!("<rect x=\"1\" y=\"1\" width=\"8\" height=\"8\" fill=\"{col}\"/>"), 5.0)
                }
                (LineEnd::None, _) => unreachable!(),
            };
            let s = format!(
                "    <marker id=\"{id}\" viewBox=\"0 0 10 10\" refX=\"{ref_x}\" refY=\"5\" markerWidth=\"4\" \
                 markerHeight=\"4\" markerUnits=\"strokeWidth\" orient=\"auto\" overflow=\"visible\"{op}>{shape}</marker>\n"
            );
            self.defs.insert(id.clone(), s);
        }
        id
    }
}

fn hexa(c: Color) -> String {
    let h = &c.to_hex()[1..];
    if c.is_opaque() {
        h.to_string()
    } else {
        format!("{h}{:02x}", c.a)
    }
}

fn bg_key(bg: Background) -> String {
    if bg.opaque {
        format!("-on-{}", hexa(bg.color))
    } else {
        String::new()
    }
}

fn bg_rect(bg: Background, size: f64) -> String {
    if !bg.opaque {
        return String::new();
    }
    let mut a = Attrs::default();
    a.push("width", &fmt_num(size));
    a.push("height", &fmt_num(size));
    push_color(&mut a, "fill", bg.color);
    format!("<rect{}/>", a.0)
}

fn push_color(a: &mut Attrs, prop: &str, c: Color) {
    a.push(prop, &c.to_hex());
    if !c.is_opaque() {
        a.push(&format!("{prop}-opacity"), &fmt_coef(c.opacity()));
    }
}

/// Space-prefixed attribute list.
#[derive(Default)]
struct Attrs(String);

impl Attrs {
    fn push(&mut self, k: &str, v: &str) {
        let _ = write!(self.0, " {k}=\"{}\"", esc_attr(v));
    }
}

pub(crate) fn fmt_transform(t: Affine) -> String {
    let c = t.as_coeffs();
    if c[0] == 1.0 && c[1] == 0.0 && c[2] == 0.0 && c[3] == 1.0 {
        format!("translate({} {})", fmt_num(c[4]), fmt_num(c[5]))
    } else {
        format!(
            "matrix({} {} {} {} {} {})",
            fmt_coef(c[0]),
            fmt_coef(c[1]),
            fmt_coef(c[2]),
            fmt_coef(c[3]),
            fmt_num(c[4]),
            fmt_num(c[5])
        )
    }
}

/// Absolute path data.
pub fn path_d(p: &BezPath) -> String {
    let mut s = String::new();
    let pt = |s: &mut String, p: kurbo::Point| {
        let _ = write!(s, "{},{}", fmt_num(p.x), fmt_num(p.y));
    };
    for el in p.elements() {
        if !s.is_empty() {
            s.push(' ');
        }
        match *el {
            PathEl::MoveTo(p) => {
                s.push('M');
                pt(&mut s, p);
            }
            PathEl::LineTo(p) => {
                s.push('L');
                pt(&mut s, p);
            }
            PathEl::QuadTo(a, b) => {
                s.push('Q');
                pt(&mut s, a);
                s.push(' ');
                pt(&mut s, b);
            }
            PathEl::CurveTo(a, b, c) => {
                s.push('C');
                pt(&mut s, a);
                s.push(' ');
                pt(&mut s, b);
                s.push(' ');
                pt(&mut s, c);
            }
            PathEl::ClosePath => s.push('Z'),
        }
    }
    s
}

/// Path data for a pie or arc using SVG `A` commands, so other editors see a true arc.
fn arc_d(a: &EllipticArc, pie: bool) -> String {
    let mut s = String::new();
    let p0 = a.start_point();
    if pie {
        let _ = write!(s, "M{},{} L{},{}", fmt_num(a.center.x), fmt_num(a.center.y), fmt_num(p0.x), fmt_num(p0.y));
    } else {
        let _ = write!(s, "M{},{}", fmt_num(p0.x), fmt_num(p0.y));
    }
    let sweep = a.sweep_angle.clamp(-360.0, 360.0);
    // An SVG arc can't draw a full ellipse, so split anything over 180 degrees in two.
    let parts = if sweep.abs() > 180.0 { 2 } else { 1 };
    let flag = if sweep >= 0.0 { 1 } else { 0 };
    for i in 1..=parts {
        let p = a.point_at(a.start_angle + sweep * i as f64 / parts as f64);
        let _ = write!(s, " A{},{} 0 0 {flag} {},{}", fmt_num(a.rx), fmt_num(a.ry), fmt_num(p.x), fmt_num(p.y));
    }
    if pie {
        s.push_str(" Z");
    }
    s
}

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            _ => o.push(c),
        }
    }
    o
}

fn esc_attr(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '"' => o.push_str("&quot;"),
            '\n' => o.push_str("&#10;"),
            '\t' => o.push_str("&#9;"),
            '\r' => o.push_str("&#13;"),
            _ => o.push(c),
        }
    }
    o
}
