//! SVG text -> Document.
//!
//! Two jobs: read our own files back exactly (using the `draw:` attributes where SVG
//! has no equivalent), and open plain SVG from other programs as faithfully as the
//! Draw object model allows. Anything that can't be represented is dropped with a
//! human-readable warning rather than failing the whole file.

use super::css::{declarations, StyleSheet};
use super::parse::{length, number_list, path_data, points_list, transform_list};
use super::{NS_DRAW, NS_SVG, NS_XLINK};
use crate::color::Color;
use crate::model::*;
use kurbo::{Affine, BezPath, Point, Rect, Shape, Vec2};
use roxmltree::Node;
use std::collections::{HashMap, HashSet};
use std::fmt;

const NS_XML: &str = "http://www.w3.org/XML/1998/namespace";
const NS_INKSCAPE: &str = "http://www.inkscape.org/namespaces/inkscape";
const MAX_USE_DEPTH: usize = 16;

#[derive(Debug, Clone, PartialEq)]
pub enum ReadError {
    /// Not well-formed XML.
    Xml(String),
    /// Well-formed XML whose root element is not `<svg>`.
    NotSvg(String),
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadError::Xml(e) => write!(f, "not a valid XML file: {e}"),
            ReadError::NotSvg(t) => write!(f, "not an SVG file (root element is <{t}>)"),
        }
    }
}

impl std::error::Error for ReadError {}

#[derive(Debug, Clone)]
pub struct ReadResult {
    pub document: Document,
    /// Things that were approximated or dropped, de-duplicated, in order found.
    pub warnings: Vec<String>,
}

/// Parse an SVG file.
pub fn read_svg(text: &str) -> Result<ReadResult, ReadError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let opts = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let xml = roxmltree::Document::parse_with_options(text, opts).map_err(|e| ReadError::Xml(e.to_string()))?;
    let root = xml.root_element();
    if !is_svg(root) || root.tag_name().name() != "svg" {
        return Err(ReadError::NotSvg(root.tag_name().name().to_string()));
    }

    let mut cx = Ctx::new(&xml);
    let mut doc = Document::new();
    let ours = root.attribute((NS_DRAW, "version")).is_some();

    // Page size and the mapping from the root viewBox to px.
    let w_attr = root.attribute("width").and_then(abs_length);
    let h_attr = root.attribute("height").and_then(abs_length);
    let vb = root.attribute("viewBox").map(number_list).filter(|v| v.len() == 4 && v[2] > 0.0 && v[3] > 0.0);
    let (page_w, page_h, root_t) = match (&vb, ours) {
        // Our own files: the viewBox is the page in px.
        (Some(v), true) => (v[2], v[3], Affine::translate((-v[0], -v[1]))),
        (Some(v), false) => {
            let pw = w_attr.unwrap_or(if let Some(h) = h_attr { h * v[2] / v[3] } else { v[2] });
            let ph = h_attr.unwrap_or(if w_attr.is_some() { pw * v[3] / v[2] } else { v[3] });
            let t = viewbox_transform(v, pw, ph, root.attribute("preserveAspectRatio"), &mut cx);
            (pw, ph, t)
        }
        (None, _) => {
            let d = Page::default();
            (w_attr.unwrap_or(d.width), h_attr.unwrap_or(d.height), Affine::IDENTITY)
        }
    };
    doc.page.width = page_w;
    doc.page.height = page_h;
    cx.viewport = match &vb {
        Some(v) => (v[2], v[3]),
        None => (page_w, page_h),
    };

    read_document_settings(root, &mut doc);

    for n in root.children().filter(|n| n.is_element()) {
        if is_svg(n) && n.tag_name().name() == "title" && doc.title.is_none() {
            doc.title = Some(n.text().unwrap_or("").trim().to_string()).filter(|s| !s.is_empty());
        }
        if is_svg(n) && n.tag_name().name() == "metadata" {
            for p in n.descendants().filter(|d| d.has_tag_name((NS_DRAW, "palette"))) {
                for c in p.children().filter(|c| c.has_tag_name((NS_DRAW, "color"))) {
                    if let Some(col) = c.attribute("value").and_then(Color::parse) {
                        doc.palette.push(col);
                    }
                }
            }
        }
    }

    let inh = Inherited::default();
    let root_props = cx.props(root);
    let inh = cx.apply_props(&inh, &root_props);
    for n in root.children().filter(|n| n.is_element()) {
        if let Some(mut s) = cx.element(n, &inh) {
            if !is_near_identity(root_t) {
                s.transform = root_t * s.transform;
            }
            doc.symbols.push(s);
        }
    }

    Ok(ReadResult { document: doc, warnings: cx.warnings })
}

fn read_document_settings(root: Node, doc: &mut Document) {
    let d = |k: &str| root.attribute((NS_DRAW, k));
    let flag = |k: &str| d(k).map(|v| v == "true" || v == "1");
    doc.rulers.units = match d("units") {
        Some("cm") => Units::Centimetres,
        Some("in") => Units::Inches,
        _ => {
            let w = root.attribute("width").unwrap_or("");
            if w.ends_with("in") {
                Units::Inches
            } else {
                Units::Centimetres
            }
        }
    };
    doc.rulers.divisions =
        d("ruler-divisions").and_then(|v| v.parse().ok()).filter(|v| *v > 0).unwrap_or(match doc.rulers.units {
            Units::Inches => 8,
            Units::Centimetres => 10,
        });
    if let Some(v) = flag("rulers") {
        doc.rulers.visible = v;
    }
    if let Some(v) = flag("snap") {
        doc.rulers.snap = v;
    }
    if let Some(v) = flag("grid") {
        doc.rulers.grid = v;
    }
    doc.rulers.grid_spacing = d("grid-spacing")
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| *v > 0.0 && v.is_finite())
        .unwrap_or(doc.rulers.units.default_grid());
    if let Some(v) = flag("reduce-to-fit") {
        doc.page.reduce_to_fit = v;
    }
    if let Some(m) = d("margins").map(number_list) {
        if m.len() == 4 {
            doc.page.margins = Margins { top: m[0], right: m[1], bottom: m[2], left: m[3] };
        }
    }
    // The file keeps 3 decimals of a px; give back exact metric or inch values.
    let u = doc.rulers.units;
    for v in [
        &mut doc.page.width,
        &mut doc.page.height,
        &mut doc.page.margins.top,
        &mut doc.page.margins.right,
        &mut doc.page.margins.bottom,
        &mut doc.page.margins.left,
        &mut doc.rulers.grid_spacing,
    ] {
        *v = tidy_length(*v, u);
    }
}

/// `px` rounded to 0.01 mm (or 0.001 inch) if it is within 0.002 px of it.
fn tidy_length(px: f64, units: Units) -> f64 {
    // Count thousandths of the unit, then scale as `1.25 * PX_PER_CM` would.
    let unit = units.px_per_unit();
    let r = ((px / unit * 1000.0).round() / 1000.0) * unit;
    if (r - px).abs() < 0.002 {
        r
    } else {
        px
    }
}

fn is_svg(n: Node) -> bool {
    matches!(n.tag_name().namespace(), None | Some(NS_SVG))
}

fn abs_length(v: &str) -> Option<f64> {
    if v.trim().ends_with('%') {
        return None;
    }
    length(v, 0.0).filter(|v| *v > 0.0)
}

fn is_near_identity(t: Affine) -> bool {
    let c = t.as_coeffs();
    (c[0] - 1.0).abs() < 1e-4
        && c[1].abs() < 1e-9
        && c[2].abs() < 1e-9
        && (c[3] - 1.0).abs() < 1e-4
        && c[4].abs() < 1e-6
        && c[5].abs() < 1e-6
}

fn viewbox_transform(vb: &[f64], w: f64, h: f64, par: Option<&str>, cx: &mut Ctx) -> Affine {
    let sx = w / vb[2];
    let sy = h / vb[3];
    let par = par.unwrap_or("xMidYMid meet").trim();
    if par == "none" {
        return Affine::scale_non_uniform(sx, sy) * Affine::translate((-vb[0], -vb[1]));
    }
    let slice = par.ends_with("slice");
    let s = if slice { sx.max(sy) } else { sx.min(sy) };
    let align = par.split_whitespace().next().unwrap_or("xMidYMid");
    let fx = if align.starts_with("xMin") {
        0.0
    } else if align.starts_with("xMax") {
        1.0
    } else {
        0.5
    };
    let fy = if align.contains("YMin") {
        0.0
    } else if align.contains("YMax") {
        1.0
    } else {
        0.5
    };
    if slice {
        cx.warn("viewBox 'slice' scaling: content outside the page is kept, not clipped");
    }
    Affine::translate(((w - vb[2] * s) * fx, (h - vb[3] * s) * fy))
        * Affine::scale(s)
        * Affine::translate((-vb[0], -vb[1]))
}

#[derive(Clone, Debug, PartialEq)]
enum Paint {
    None,
    Color(Color),
    Current,
    Url(String, Option<Box<Paint>>),
}

/// Inherited presentation properties while descending the tree.
#[derive(Clone, Debug)]
struct Inherited {
    fill: Paint,
    fill_opacity: f64,
    fill_rule: FillRule,
    stroke: Paint,
    stroke_opacity: f64,
    stroke_width: f64,
    cap: LineCap,
    join: LineJoin,
    miter: f64,
    dash: Option<Vec<f64>>,
    color: Color,
    font_family: String,
    font_size: f64,
    bold: bool,
    italic: bool,
    underline: bool,
    anchor: TextAlign,
    hidden: bool,
    // Not inherited in CSS terms; reset per element in `apply_props`.
    opacity: f64,
    non_scaling: bool,
    display_none: bool,
    /// Product of ancestor group opacities, pushed down onto leaves.
    group_opacity: f64,
}

impl Default for Inherited {
    /// SVG initial values (not Draw's defaults).
    fn default() -> Self {
        Inherited {
            fill: Paint::Color(Color::BLACK),
            fill_opacity: 1.0,
            fill_rule: FillRule::NonZero,
            stroke: Paint::None,
            stroke_opacity: 1.0,
            stroke_width: 1.0,
            cap: LineCap::Flat,
            join: LineJoin::Miter,
            miter: 4.0,
            dash: None,
            color: Color::BLACK,
            font_family: "serif".into(),
            font_size: 16.0,
            bold: false,
            italic: false,
            underline: false,
            anchor: TextAlign::Left,
            hidden: false,
            opacity: 1.0,
            non_scaling: false,
            display_none: false,
            group_opacity: 1.0,
        }
    }
}

const PRESENTATION_ATTRS: &[&str] = &[
    "fill",
    "fill-opacity",
    "fill-rule",
    "stroke",
    "stroke-opacity",
    "stroke-width",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-dasharray",
    "color",
    "font-family",
    "font-size",
    "font-weight",
    "font-style",
    "text-decoration",
    "text-anchor",
    "visibility",
    "opacity",
    "vector-effect",
    "display",
    "stop-color",
    "stop-opacity",
    "clip-path",
    "mask",
    "filter",
    "marker-start",
    "marker-end",
    "marker-mid",
    "marker",
];

struct Ctx<'a, 'i> {
    css: StyleSheet,
    ids: HashMap<&'a str, Node<'a, 'i>>,
    warnings: Vec<String>,
    seen: HashSet<String>,
    viewport: (f64, f64),
    use_depth: usize,
}

impl<'a, 'i> Ctx<'a, 'i> {
    fn new(xml: &'a roxmltree::Document<'i>) -> Self {
        let mut warnings = Vec::new();
        let mut css_src = String::new();
        let mut ids = HashMap::new();
        for n in xml.descendants().filter(|n| n.is_element()) {
            if let Some(id) = n.attribute("id") {
                ids.entry(id).or_insert(n);
            }
            if is_svg(n) && n.tag_name().name() == "style" && n.attribute("type").is_none_or(|t| t == "text/css") {
                for t in n.children().filter_map(|c| c.text()) {
                    css_src.push_str(t);
                    css_src.push('\n');
                }
            }
        }
        let css = StyleSheet::parse(&css_src, &mut warnings);
        let mut cx = Ctx { css, ids, warnings: Vec::new(), seen: HashSet::new(), viewport: (0.0, 0.0), use_depth: 0 };
        for w in warnings {
            cx.warn(w);
        }
        cx
    }

    fn warn(&mut self, w: impl Into<String>) {
        let w = w.into();
        if self.seen.insert(w.clone()) {
            self.warnings.push(w);
        }
    }

    /// Property declarations for an element in cascade order: presentation
    /// attributes, then stylesheet rules, then the `style` attribute.
    fn props(&self, n: Node) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for a in n.attributes() {
            if a.namespace().is_none() && PRESENTATION_ATTRS.contains(&a.name()) {
                out.push((a.name().to_string(), a.value().to_string()));
            }
        }
        if !self.css.rules.is_empty() {
            let classes: Vec<&str> = n.attribute("class").unwrap_or("").split_whitespace().collect();
            for (k, v) in self.css.matching(n.tag_name().name(), n.attribute("id"), &classes) {
                out.push((k.clone(), v.clone()));
            }
        }
        if let Some(s) = n.attribute("style") {
            out.extend(declarations(s));
        }
        out
    }

    fn apply_props(&mut self, parent: &Inherited, props: &[(String, String)]) -> Inherited {
        let mut s = parent.clone();
        s.group_opacity = parent.group_opacity * parent.opacity;
        s.opacity = 1.0;
        s.non_scaling = false;
        s.display_none = false;
        let font_size = parent.font_size;
        for (k, v) in props {
            let v = v.trim();
            if v == "inherit" {
                continue;
            }
            match k.as_str() {
                "fill" => {
                    if let Some(p) = self.paint(v) {
                        s.fill = p
                    }
                }
                "stroke" => {
                    if let Some(p) = self.paint(v) {
                        s.stroke = p
                    }
                }
                "fill-opacity" => s.fill_opacity = opacity(v).unwrap_or(s.fill_opacity),
                "stroke-opacity" => s.stroke_opacity = opacity(v).unwrap_or(s.stroke_opacity),
                "opacity" => s.opacity = opacity(v).unwrap_or(1.0),
                "fill-rule" => s.fill_rule = if v == "evenodd" { FillRule::EvenOdd } else { FillRule::NonZero },
                "stroke-width" => {
                    let diag = (self.viewport.0.hypot(self.viewport.1)) / 2f64.sqrt();
                    if let Some(w) = length(v, diag).filter(|w| *w >= 0.0) {
                        s.stroke_width = w;
                    }
                }
                "stroke-linecap" => {
                    s.cap = match v {
                        "round" => LineCap::Round,
                        "square" => LineCap::Square,
                        _ => LineCap::Flat,
                    }
                }
                "stroke-linejoin" => {
                    s.join = match v {
                        "round" => LineJoin::Round,
                        "bevel" => LineJoin::Bevel,
                        _ => LineJoin::Miter,
                    }
                }
                "stroke-miterlimit" => {
                    if let Some(m) = v.parse::<f64>().ok().filter(|m| *m >= 1.0) {
                        s.miter = m;
                    }
                }
                "stroke-dasharray" => s.dash = dash_array(v),
                "color" => {
                    if let Some(c) = Color::parse(v) {
                        s.color = c
                    }
                }
                "font-family" => s.font_family = v.to_string(),
                "font-size" => {
                    if let Some(px) = font_size_px(v, font_size) {
                        s.font_size = px;
                    }
                }
                "font-weight" => {
                    s.bold = match v {
                        "bold" | "bolder" => true,
                        "normal" | "lighter" => false,
                        n => n.parse::<u32>().map(|w| w >= 600).unwrap_or(s.bold),
                    }
                }
                "font-style" => s.italic = v == "italic" || v.starts_with("oblique"),
                "text-decoration" | "text-decoration-line" => s.underline = v.contains("underline"),
                "text-anchor" => {
                    s.anchor = match v {
                        "middle" => TextAlign::Center,
                        "end" => TextAlign::Right,
                        _ => TextAlign::Left,
                    }
                }
                "visibility" => s.hidden = v == "hidden" || v == "collapse",
                "display" => s.display_none = v == "none",
                "vector-effect" => s.non_scaling = v == "non-scaling-stroke",
                "clip-path" | "mask" | "filter" if v != "none" => {
                    self.warn(format!("'{k}' is not supported and was ignored"));
                }
                "font" => self.warn("the 'font' shorthand is not supported; use font-family/font-size"),
                _ => {}
            }
        }
        s
    }

    fn paint(&mut self, v: &str) -> Option<Paint> {
        if v == "none" {
            return Some(Paint::None);
        }
        if v.eq_ignore_ascii_case("currentcolor") {
            return Some(Paint::Current);
        }
        if let Some(rest) = v.strip_prefix("url(") {
            let close = rest.find(')')?;
            let id = rest[..close].trim().trim_matches(['"', '\'']).trim_start_matches('#').to_string();
            let fallback = rest[close + 1..].trim();
            let fb = if fallback.is_empty() { None } else { self.paint(fallback).map(Box::new) };
            return Some(Paint::Url(id, fb));
        }
        match Color::parse(v) {
            Some(c) => Some(Paint::Color(c)),
            None => {
                self.warn(format!("unsupported paint '{v}' ignored"));
                None
            }
        }
    }

    // ---- elements -------------------------------------------------------------

    fn element(&mut self, n: Node<'a, 'i>, parent: &Inherited) -> Option<Symbol> {
        if !is_svg(n) {
            return None; // foreign-namespace elements (sodipodi:namedview etc.)
        }
        let tag = n.tag_name().name();
        match tag {
            "defs" | "title" | "desc" | "metadata" | "style" | "script" | "linearGradient" | "radialGradient"
            | "pattern" | "clipPath" | "mask" | "marker" | "symbol" | "filter" | "font" | "font-face"
            | "color-profile" | "cursor" | "view" | "animate" | "set" | "animateTransform" | "animateMotion" => {
                return None
            }
            _ => {}
        }
        let props = self.props(n);
        let inh = self.apply_props(parent, &props);
        if inh.display_none {
            return None;
        }
        if n.attribute("requiredExtensions").is_some() {
            return None;
        }

        let mut transform = match n.attribute("transform") {
            Some(t) => transform_list(t).unwrap_or_else(|| {
                self.warn(format!("bad transform '{t}' ignored"));
                Affine::IDENTITY
            }),
            None => Affine::IDENTITY,
        };

        let kind = match tag {
            "g" | "a" => SymbolKind::Group(self.group_children(n, &inh, false)),
            "switch" => SymbolKind::Group(self.group_children(n, &inh, true)),
            "svg" => {
                let (g, t) = self.nested_svg(n, &inh, None, None);
                transform *= t;
                SymbolKind::Group(g)
            }
            "use" => {
                let (kind, t) = self.use_element(n, &inh)?;
                transform *= t;
                kind
            }
            "text" => {
                if inh.hidden {
                    return None;
                }
                SymbolKind::Text(self.text(n, &inh))
            }
            _ => {
                if inh.hidden {
                    return None;
                }
                self.shape(n, tag)?
            }
        };

        if let SymbolKind::Group(g) = &kind {
            if g.children.is_empty() && !matches!(tag, "g") {
                return None;
            }
        }

        let style = match &kind {
            SymbolKind::Group(_) => Style::default(),
            SymbolKind::Bitmap(_) => Style::default(),
            SymbolKind::Text(t) => {
                let bounds = t.bounds();
                let mut st = self.style(n, &inh, Some(bounds));
                if !matches!(inh.stroke, Paint::Color(_) | Paint::Current | Paint::Url(..)) {
                    st.line = LineStyle::default();
                }
                st
            }
            k => {
                let bounds = k.outline().map(|p| p.bounding_box());
                let mut st = self.style(n, &inh, bounds);
                if matches!(k, SymbolKind::Line { .. }) {
                    st.fill = Fill::None; // SVG never fills <line>
                }
                st
            }
        };

        for m in ["marker-start", "marker-end", "marker-mid", "marker"] {
            if props.iter().any(|(k, v)| k == m && v != "none")
                && n.attribute((NS_DRAW, "start")).is_none()
                && n.attribute((NS_DRAW, "end")).is_none()
            {
                self.warn("line-end markers from other programs are not supported and were dropped");
            }
        }

        let name = n.attribute((NS_DRAW, "name")).or_else(|| n.attribute((NS_INKSCAPE, "label"))).map(str::to_owned);
        Some(Symbol { id: n.attribute("id").map(str::to_owned), name, transform, style, kind })
    }

    fn group_children(&mut self, n: Node<'a, 'i>, inh: &Inherited, first_only: bool) -> Group {
        // Group opacity is pushed down onto each child (see `apply_props`), which is
        // exact unless children overlap. For <switch> we can't evaluate conditions,
        // so the first child that reads is used.
        let mut children = Vec::new();
        for c in n.children().filter(|c| c.is_element()) {
            if let Some(s) = self.element(c, inh) {
                children.push(s);
                if first_only {
                    break;
                }
            }
        }
        if inh.opacity < 1.0 && children.len() > 1 {
            self.warn("group opacity applied to each member separately (overlaps may look different)");
        }
        let blend = n.attribute((NS_DRAW, "blend-steps")).and_then(|s| s.parse::<u32>().ok()).map(|steps| Blend {
            steps: steps.clamp(1, 100),
            reverse_points: n.attribute((NS_DRAW, "blend-reverse")) == Some("true"),
        });
        Group { children, blend }
    }

    /// Nested `<svg>` or a `<symbol>` instantiated by `<use>`: a group with the
    /// viewBox mapping. Clipping to the viewport is not supported.
    fn nested_svg(&mut self, n: Node<'a, 'i>, inh: &Inherited, w: Option<f64>, h: Option<f64>) -> (Group, Affine) {
        let (vw, vh) = self.viewport;
        let x = n.attribute("x").and_then(|v| length(v, vw)).unwrap_or(0.0);
        let y = n.attribute("y").and_then(|v| length(v, vh)).unwrap_or(0.0);
        let w = w.or_else(|| n.attribute("width").and_then(|v| length(v, vw))).unwrap_or(vw);
        let h = h.or_else(|| n.attribute("height").and_then(|v| length(v, vh))).unwrap_or(vh);
        let vb = n.attribute("viewBox").map(number_list).filter(|v| v.len() == 4 && v[2] > 0.0 && v[3] > 0.0);
        let mut t = Affine::translate((x, y));
        let saved = self.viewport;
        if let Some(vb) = &vb {
            t *= viewbox_transform(vb, w, h, n.attribute("preserveAspectRatio"), self);
            self.viewport = (vb[2], vb[3]);
        } else {
            self.viewport = (w, h);
        }
        let g = self.group_children(n, inh, false);
        self.viewport = saved;
        (g, t)
    }

    fn use_element(&mut self, n: Node<'a, 'i>, inh: &Inherited) -> Option<(SymbolKind, Affine)> {
        let href = n.attribute((NS_XLINK, "href")).or_else(|| n.attribute("href"))?;
        let Some(id) = href.strip_prefix('#') else {
            self.warn("references to external files in <use> are not supported");
            return None;
        };
        let Some(&target) = self.ids.get(id) else {
            self.warn(format!("<use> refers to missing element '#{id}'"));
            return None;
        };
        if self.use_depth >= MAX_USE_DEPTH {
            self.warn("<use> nesting too deep (circular reference?)");
            return None;
        }
        let (vw, vh) = self.viewport;
        let x = n.attribute("x").and_then(|v| length(v, vw)).unwrap_or(0.0);
        let y = n.attribute("y").and_then(|v| length(v, vh)).unwrap_or(0.0);
        self.use_depth += 1;
        let result = if target.tag_name().name() == "symbol" || target.tag_name().name() == "svg" {
            let w = n.attribute("width").and_then(|v| length(v, vw));
            let h = n.attribute("height").and_then(|v| length(v, vh));
            let (g, t) = self.nested_svg(target, inh, w, h);
            Some((SymbolKind::Group(g), Affine::translate((x, y)) * t))
        } else {
            self.element(target, inh).map(|mut s| {
                // The clone is a new object: keep its name but not its id.
                s.id = None;
                (SymbolKind::Group(Group { children: vec![s], blend: None }), Affine::translate((x, y)))
            })
        };
        self.use_depth -= 1;
        result
    }

    fn shape(&mut self, n: Node, tag: &str) -> Option<SymbolKind> {
        let (vw, vh) = self.viewport;
        let vd = vw.hypot(vh) / 2f64.sqrt();
        let lx = |k: &str| n.attribute(k).and_then(|v| length(v, vw));
        let ly = |k: &str| n.attribute(k).and_then(|v| length(v, vh));
        let ld = |k: &str| n.attribute(k).and_then(|v| length(v, vd));
        let d = |k: &str| n.attribute((NS_DRAW, k)).and_then(|v| v.parse::<f64>().ok());
        Some(match tag {
            "rect" => {
                let (w, h) = (lx("width")?, ly("height")?);
                if w <= 0.0 || h <= 0.0 {
                    return None;
                }
                let (x, y) = (lx("x").unwrap_or(0.0), ly("y").unwrap_or(0.0));
                let rx = lx("rx").filter(|v| *v >= 0.0);
                let ry = ly("ry").filter(|v| *v >= 0.0);
                let (rx, ry) = match (rx, ry) {
                    (Some(a), Some(b)) => (a, b),
                    (Some(a), None) => (a, a),
                    (None, Some(b)) => (b, b),
                    (None, None) => (0.0, 0.0),
                };
                SymbolKind::Rect { rect: Rect::new(x, y, x + w, y + h), rx: rx.min(w / 2.0), ry: ry.min(h / 2.0) }
            }
            "circle" => {
                let r = ld("r")?;
                if r <= 0.0 {
                    return None;
                }
                SymbolKind::Ellipse {
                    center: Point::new(lx("cx").unwrap_or(0.0), ly("cy").unwrap_or(0.0)),
                    rx: r,
                    ry: r,
                }
            }
            "ellipse" => {
                let (rx, ry) = (lx("rx")?, ly("ry")?);
                if rx <= 0.0 || ry <= 0.0 {
                    return None;
                }
                SymbolKind::Ellipse { center: Point::new(lx("cx").unwrap_or(0.0), ly("cy").unwrap_or(0.0)), rx, ry }
            }
            "line" => SymbolKind::Line {
                p0: Point::new(lx("x1").unwrap_or(0.0), ly("y1").unwrap_or(0.0)),
                p1: Point::new(lx("x2").unwrap_or(0.0), ly("y2").unwrap_or(0.0)),
            },
            "polyline" | "polygon" => {
                let points = points_list(n.attribute("points").unwrap_or(""));
                if points.len() < 2 {
                    return None;
                }
                SymbolKind::Polyline { points, closed: tag == "polygon" }
            }
            "path" => {
                let (path, err) = path_data(n.attribute("d").unwrap_or(""));
                if err.is_some() {
                    self.warn("path data error: drawing stopped at the error, as SVG requires");
                }
                if path.elements().is_empty() {
                    return None;
                }
                match n.attribute((NS_DRAW, "kind")) {
                    Some(k @ ("pie" | "arc")) => {
                        if let (Some(cx), Some(cy), Some(rx), Some(ry), Some(st), Some(sw)) =
                            (d("cx"), d("cy"), d("rx"), d("ry"), d("start"), d("sweep"))
                        {
                            let a = EllipticArc {
                                center: Point::new(cx, cy),
                                rx,
                                ry,
                                start_angle: st,
                                sweep_angle: sw.clamp(-360.0, 360.0),
                            };
                            return Some(if k == "pie" { SymbolKind::Pie(a) } else { SymbolKind::Arc(a) });
                        }
                        SymbolKind::Curve(Curve { path, nodes: vec![], connected: false, chain: false })
                    }
                    Some("freehand") => SymbolKind::Freehand { path },
                    _ => {
                        let nodes = n
                            .attribute((NS_DRAW, "nodes"))
                            .map(|s| {
                                s.chars()
                                    .filter_map(|c| match c {
                                        's' => Some(NodeKind::Smooth),
                                        'c' => Some(NodeKind::Cusp),
                                        _ => None,
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        let connected = n.attribute((NS_DRAW, "connected")) == Some("true");
                        let chain = connected && n.attribute((NS_DRAW, "chain")) == Some("true");
                        SymbolKind::Curve(Curve { path, nodes, connected, chain })
                    }
                }
            }
            "image" => {
                let href = n.attribute((NS_XLINK, "href")).or_else(|| n.attribute("href"))?;
                let (Some(w), Some(h)) = (lx("width"), ly("height")) else {
                    self.warn("image without width/height skipped");
                    return None;
                };
                if w <= 0.0 || h <= 0.0 {
                    return None;
                }
                if n.attribute("preserveAspectRatio").is_some_and(|p| p.trim() != "none") {
                    self.warn("image aspect-ratio settings ignored; images are stretched to their box");
                }
                let (x, y) = (lx("x").unwrap_or(0.0), ly("y").unwrap_or(0.0));
                SymbolKind::Bitmap(Bitmap { rect: Rect::new(x, y, x + w, y + h), href: href.to_string() })
            }
            "foreignObject" => {
                self.warn("<foreignObject> (embedded HTML) is not supported");
                return None;
            }
            other => {
                self.warn(format!("unsupported element <{other}> skipped"));
                return None;
            }
        })
    }

    fn text(&mut self, n: Node<'a, 'i>, inh: &Inherited) -> Text {
        let (vw, vh) = self.viewport;
        let first = |s: Option<&str>, pct: f64| s.and_then(|v| number_list_lengths(v, pct).first().copied());
        let mut origin = Point::new(
            first(n.attribute("x"), vw).unwrap_or(f64::NAN),
            first(n.attribute("y"), vh).unwrap_or(f64::NAN),
        );
        let preserve = n.ancestors().find_map(|a| a.attribute((NS_XML, "space"))) == Some("preserve");

        let mut lines: Vec<String> = vec![String::new()];
        let mut line_ys: Vec<f64> = Vec::new();
        let mut any_content = false;
        let mut path: Option<BezPath> = None;
        for c in n.children() {
            if c.is_text() {
                lines.last_mut().unwrap().push_str(c.text().unwrap_or(""));
                any_content = true;
            } else if c.is_element() && is_svg(c) {
                let ctag = c.tag_name().name();
                if ctag == "textPath" && path.is_none() {
                    path = self.text_path(c);
                    if path.is_none() {
                        self.warn("text on a path whose path can't be found is read as plain text");
                    }
                }
                if ctag != "tspan" && ctag != "textPath" && ctag != "a" {
                    continue;
                }
                let cy = first(c.attribute("y"), vh);
                let soft = c.attribute((NS_DRAW, "soft")) == Some("true");
                let new_line = cy.is_some() || c.attribute("dy").is_some();
                if soft && any_content {
                    // A line our writer wrapped: part of the previous paragraph.
                    lines.last_mut().unwrap().push(' ');
                } else if new_line && any_content {
                    lines.push(String::new());
                }
                if let Some(y) = cy {
                    line_ys.push(y);
                }
                if origin.x.is_nan() {
                    origin.x = first(c.attribute("x"), vw).unwrap_or(f64::NAN);
                }
                if origin.y.is_nan() {
                    origin.y = cy.unwrap_or(f64::NAN);
                }
                let s: String = c.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect();
                lines.last_mut().unwrap().push_str(&s);
                any_content = true;
            }
        }
        if !preserve {
            for l in &mut lines {
                let collapsed: Vec<&str> = l.split_whitespace().collect();
                *l = collapsed.join(" ");
            }
        } else {
            for l in &mut lines {
                *l = l.replace(['\n', '\r', '\t'], " ");
            }
        }
        // Text on a path keeps its origin at the start of the path.
        if let Some(start) = path.as_ref().and_then(|p| p.elements().first()).and_then(|e| e.end_point()) {
            origin = start;
        }
        if origin.x.is_nan() {
            origin.x = 0.0;
        }
        if origin.y.is_nan() {
            origin.y = 0.0;
        }
        let line_spacing = n
            .attribute((NS_DRAW, "line-spacing"))
            .and_then(|v| v.parse::<f64>().ok())
            .or_else(|| {
                (line_ys.len() >= 2 && inh.font_size > 0.0).then(|| ((line_ys[1] - line_ys[0]) / inh.font_size).abs())
            })
            .filter(|v| *v > 0.0)
            .unwrap_or(1.2);
        Text {
            origin,
            lines,
            font: Font {
                family: inh.font_family.clone(),
                size: inh.font_size,
                bold: inh.bold,
                italic: inh.italic,
                underline: inh.underline,
            },
            align: inh.anchor,
            line_spacing,
            wrap_width: n.attribute((NS_DRAW, "wrap-width")).and_then(|v| v.parse::<f64>().ok()).filter(|w| *w > 0.0),
            path,
        }
    }

    /// The path a `<textPath>` refers to, in the text's coordinates.
    fn text_path(&mut self, tp: Node) -> Option<BezPath> {
        let href = tp.attribute((NS_XLINK, "href")).or_else(|| tp.attribute("href"))?;
        let target = *self.ids.get(href.strip_prefix('#')?)?;
        let mut p = match target.tag_name().name() {
            "path" => path_data(target.attribute("d").unwrap_or("")).0,
            tag => self.shape(target, tag).and_then(|k| k.outline())?,
        };
        if let Some(t) = target.attribute("transform").and_then(transform_list) {
            p.apply_affine(t);
        }
        if tp.attribute("startOffset").is_some_and(|o| !matches!(o.trim(), "0" | "0%" | "50%" | "100%")) {
            self.warn("text-on-path start offsets other than the start, middle or end are not supported");
        }
        (!p.elements().is_empty()).then_some(p)
    }

    // ---- style ----------------------------------------------------------------

    fn style(&mut self, n: Node, inh: &Inherited, bounds: Option<Rect>) -> Style {
        let d = |k: &str| n.attribute((NS_DRAW, k));
        let op = inh.group_opacity * inh.opacity;
        let mut st = Style { fill_rule: inh.fill_rule, ..Style::default() };
        if let Some(c) = d("background").and_then(Color::parse) {
            st.background.color = c;
        }
        st.background.opaque = d("background-opaque") == Some("true");

        let fill_color = d("fill-color").and_then(Color::parse).unwrap_or(Color::BLACK);
        st.fill = match d("fill") {
            Some("hatch") => Fill::Hatch {
                style: d("hatch").and_then(HatchStyle::from_keyword).unwrap_or(HatchStyle::Cross),
                color: fill_color,
            },
            Some("pattern") => {
                let mut bits = [0u8; 8];
                if let Some(h) = d("pattern") {
                    for (i, b) in bits.iter_mut().enumerate() {
                        *b = h.get(i * 2..i * 2 + 2).and_then(|s| u8::from_str_radix(s, 16).ok()).unwrap_or(0);
                    }
                }
                Fill::Pattern { bits, color: fill_color }
            }
            _ => self.fill_from_paint(&inh.fill.clone(), inh, inh.fill_opacity * op, bounds),
        };

        let l = &mut st.line;
        l.cap = inh.cap;
        l.join = inh.join;
        l.miter_limit = inh.miter;
        let stroke = self.fill_from_paint(&inh.stroke.clone(), inh, inh.stroke_opacity * op, bounds);
        let l = &mut st.line;
        match stroke {
            Fill::None => {
                l.visible = false;
                l.color = d("line-color").and_then(Color::parse).unwrap_or(Color::BLACK);
            }
            Fill::Solid(c) => {
                l.visible = true;
                l.color = c;
            }
            Fill::Gradient(g) => {
                l.visible = true;
                l.color = g.stops.first().map(|s| s.1).unwrap_or(Color::BLACK);
                self.warn("gradient strokes are drawn in a solid colour");
            }
            _ => {
                l.visible = true;
                self.warn("pattern strokes are drawn in black");
            }
        }
        let l = &mut st.line;
        if inh.stroke_width <= 0.0 {
            l.visible = false;
        }
        l.width = if inh.non_scaling && inh.stroke_width <= 1.0 {
            LineWidth::Hairline
        } else {
            LineWidth::Width(inh.stroke_width)
        };
        l.dash = match (d("dash").and_then(Dash::from_keyword), &inh.dash) {
            (Some(k), _) => k,
            (None, Some(arr)) => Dash::Custom(arr.clone()),
            (None, None) => Dash::Solid,
        };
        l.start = d("start").and_then(LineEnd::from_keyword).unwrap_or(LineEnd::None);
        l.end = d("end").and_then(LineEnd::from_keyword).unwrap_or(LineEnd::None);
        st
    }

    /// Resolve a paint to a fill (also used for strokes).
    fn fill_from_paint(&mut self, p: &Paint, inh: &Inherited, opacity: f64, bounds: Option<Rect>) -> Fill {
        match p {
            Paint::None => Fill::None,
            Paint::Color(c) => Fill::Solid(c.with_opacity(opacity)),
            Paint::Current => Fill::Solid(inh.color.with_opacity(opacity)),
            Paint::Url(id, fallback) => {
                let id = id.clone();
                let Some(&node) = self.ids.get(id.as_str()) else {
                    return match fallback {
                        Some(fb) => self.fill_from_paint(fb, inh, opacity, bounds),
                        None => {
                            self.warn(format!("paint server '#{id}' not found"));
                            Fill::None
                        }
                    };
                };
                match node.tag_name().name() {
                    "linearGradient" | "radialGradient" => self.gradient(node, opacity, bounds),
                    other => {
                        self.warn(format!("<{other}> fills from other programs are not supported"));
                        match fallback {
                            Some(fb) => self.fill_from_paint(fb, inh, opacity, bounds),
                            None => Fill::Solid(Color::rgb(128, 128, 128).with_opacity(opacity)),
                        }
                    }
                }
            }
        }
    }

    fn gradient(&mut self, node: Node<'a, 'i>, opacity: f64, bounds: Option<Rect>) -> Fill {
        // Follow the href chain for inherited attributes and stops.
        let mut chain = vec![node];
        while chain.len() < 16 {
            let last = *chain.last().unwrap();
            let href = last.attribute((NS_XLINK, "href")).or_else(|| last.attribute("href"));
            match href.and_then(|h| h.strip_prefix('#')).and_then(|id| self.ids.get(id)) {
                Some(&next) if !chain.contains(&next) => chain.push(next),
                _ => break,
            }
        }
        let attr = |k: &str| chain.iter().find_map(|n| n.attribute(k));
        let stops_node =
            chain.iter().find(|n| n.children().any(|c| c.has_tag_name("stop") || c.tag_name().name() == "stop"));

        let mut stops: Vec<(f64, Color)> = Vec::new();
        if let Some(sn) = stops_node {
            for s in sn.children().filter(|c| c.is_element() && c.tag_name().name() == "stop") {
                let props = self.props(s);
                let mut color = Color::BLACK;
                let mut sop = 1.0;
                for (k, v) in &props {
                    match k.as_str() {
                        "stop-color" => color = Color::parse(v).unwrap_or(color),
                        "stop-opacity" => sop = opacity_str(v).unwrap_or(sop),
                        _ => {}
                    }
                }
                let mut off = s.attribute("offset").and_then(opacity_str).unwrap_or(0.0);
                if let Some(prev) = stops.last() {
                    off = off.max(prev.0);
                }
                stops.push((off, color.with_opacity(sop * opacity)));
            }
        }
        match stops.len() {
            0 => return Fill::None,
            1 => return Fill::Solid(stops[0].1),
            _ => {}
        }
        if attr("spreadMethod").is_some_and(|s| s != "pad") {
            self.warn("gradient repeat/reflect is drawn as pad");
        }
        let user_space = attr("gradientUnits") == Some("userSpaceOnUse");
        let gt = attr("gradientTransform").and_then(transform_list).unwrap_or(Affine::IDENTITY);
        let (vw, vh) = self.viewport;
        let (pw, ph, pd) = if user_space { (vw, vh, vw.hypot(vh) / 2f64.sqrt()) } else { (1.0, 1.0, 1.0) };
        let num = |k: &str, pct: f64, def: f64| attr(k).and_then(|v| length(v, pct)).unwrap_or(def);

        // Map from gradient space to bbox units.
        let to_bbox = if user_space {
            match bounds.filter(|b| b.width() > 0.0 && b.height() > 0.0) {
                Some(b) => {
                    Affine::scale_non_uniform(1.0 / b.width(), 1.0 / b.height())
                        * Affine::translate((-b.x0, -b.y0))
                        * gt
                }
                None => {
                    self.warn("gradient on a zero-size shape drawn as a solid colour");
                    return Fill::Solid(stops[0].1);
                }
            }
        } else {
            gt
        };
        let kind = if node.tag_name().name() == "linearGradient" {
            let p1 = Point::new(num("x1", pw, 0.0), num("y1", ph, 0.0));
            let p2 = Point::new(num("x2", pw, pw), num("y2", ph, 0.0));
            GradientKind::Linear { start: to_bbox * p1, end: to_bbox * p2 }
        } else {
            let c = Point::new(num("cx", pw, pw * 0.5), num("cy", ph, ph * 0.5));
            let r = num("r", pd, pd * 0.5);
            let f = Point::new(num("fx", pw, c.x), num("fy", ph, c.y));
            let lin = to_bbox.as_coeffs();
            let (sx, sy) = (Vec2::new(lin[0], lin[1]).hypot(), Vec2::new(lin[2], lin[3]).hypot());
            let distorted = (sx - sy).abs() > 0.01 * sx.max(sy) || lin[1].abs() > 1e-9 || lin[2].abs() > 1e-9;
            if distorted && (user_space || gt != Affine::IDENTITY) {
                self.warn("an elliptical or skewed radial gradient was approximated");
            }
            GradientKind::Radial { center: to_bbox * c, radius: r * (sx * sy).sqrt(), focus: to_bbox * f }
        };
        Fill::Gradient(Gradient { kind, stops })
    }
}

fn number_list_lengths(v: &str, pct: f64) -> Vec<f64> {
    v.split(|c: char| c == ',' || c.is_whitespace()).filter(|s| !s.is_empty()).filter_map(|s| length(s, pct)).collect()
}

fn opacity(v: &str) -> Option<f64> {
    opacity_str(v)
}

fn opacity_str(v: &str) -> Option<f64> {
    let v = v.trim();
    let x = if let Some(p) = v.strip_suffix('%') {
        p.trim().parse::<f64>().ok()? / 100.0
    } else {
        v.parse::<f64>().ok()?
    };
    Some(x.clamp(0.0, 1.0))
}

fn dash_array(v: &str) -> Option<Vec<f64>> {
    if v == "none" {
        return None;
    }
    let mut a: Vec<f64> = v
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .map(|s| length(s, 0.0))
        .collect::<Option<Vec<f64>>>()?;
    if a.is_empty() || a.iter().any(|x| *x < 0.0) || a.iter().all(|x| *x == 0.0) {
        return None;
    }
    if a.len() % 2 == 1 {
        a.extend_from_within(..);
    }
    Some(a)
}

fn font_size_px(v: &str, parent: f64) -> Option<f64> {
    let kw = match v {
        "xx-small" => Some(9.0),
        "x-small" => Some(10.0),
        "small" => Some(13.0),
        "medium" => Some(16.0),
        "large" => Some(18.0),
        "x-large" => Some(24.0),
        "xx-large" => Some(32.0),
        "larger" => Some(parent * 1.2),
        "smaller" => Some(parent / 1.2),
        _ => None,
    };
    if kw.is_some() {
        return kw;
    }
    let v = v.trim();
    if let Some(e) = v.strip_suffix("em") {
        return e.parse::<f64>().ok().map(|x| x * parent);
    }
    length(v, parent).filter(|x| *x > 0.0)
}
