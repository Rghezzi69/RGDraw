//! Low-level parsers for SVG attribute micro-syntaxes: numbers, lengths, number
//! lists, path data and transform lists.

use kurbo::{Affine, Arc, BezPath, Point, SvgArc, Vec2};

/// Cursor over an attribute value, following the SVG number grammar
/// (`1.5.5` is two numbers, `1e-3` is one, commas and spaces separate).
pub struct Scanner<'a> {
    s: &'a [u8],
    pub pos: usize,
}

impl<'a> Scanner<'a> {
    pub fn new(s: &'a str) -> Self {
        Scanner { s: s.as_bytes(), pos: 0 }
    }

    pub fn skip_ws(&mut self) {
        while self.pos < self.s.len() && self.s[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    pub fn skip_sep(&mut self) {
        self.skip_ws();
        if self.peek() == Some(b',') {
            self.pos += 1;
            self.skip_ws();
        }
    }

    pub fn peek(&self) -> Option<u8> {
        self.s.get(self.pos).copied()
    }

    pub fn at_end(&mut self) -> bool {
        self.skip_ws();
        self.pos >= self.s.len()
    }

    pub fn starts_number(&mut self) -> bool {
        self.skip_ws();
        matches!(self.peek(), Some(b'0'..=b'9' | b'.' | b'-' | b'+'))
    }

    pub fn number(&mut self) -> Option<f64> {
        self.skip_ws();
        let start = self.pos;
        let s = self.s;
        let mut i = self.pos;
        if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
            i += 1;
        }
        let mut digits = false;
        while i < s.len() && s[i].is_ascii_digit() {
            i += 1;
            digits = true;
        }
        if i < s.len() && s[i] == b'.' {
            i += 1;
            while i < s.len() && s[i].is_ascii_digit() {
                i += 1;
                digits = true;
            }
        }
        if !digits {
            return None;
        }
        if i < s.len() && (s[i] == b'e' || s[i] == b'E') {
            let mut j = i + 1;
            if j < s.len() && (s[j] == b'+' || s[j] == b'-') {
                j += 1;
            }
            if j < s.len() && s[j].is_ascii_digit() {
                while j < s.len() && s[j].is_ascii_digit() {
                    j += 1;
                }
                i = j;
            }
        }
        let v = std::str::from_utf8(&s[start..i]).ok()?.parse::<f64>().ok()?;
        self.pos = i;
        v.is_finite().then_some(v)
    }

    /// Arc flags may be written without separators ("a1 1 0 011 1").
    pub fn flag(&mut self) -> Option<bool> {
        self.skip_ws();
        let v = match self.peek()? {
            b'0' => false,
            b'1' => true,
            _ => return None,
        };
        self.pos += 1;
        self.skip_sep();
        Some(v)
    }
}

/// Parse a whitespace/comma separated list of numbers. Stops at the first bad token.
pub fn number_list(s: &str) -> Vec<f64> {
    let mut sc = Scanner::new(s);
    let mut out = Vec::new();
    while let Some(v) = sc.number() {
        out.push(v);
        sc.skip_sep();
    }
    out
}

pub fn points_list(s: &str) -> Vec<Point> {
    let n = number_list(s);
    n.chunks_exact(2).map(|c| Point::new(c[0], c[1])).collect()
}

/// Length with an optional unit, converted to px. Percentages resolve against
/// `percent_of`. `em`/`ex` use a 16 px font.
pub fn length(s: &str, percent_of: f64) -> Option<f64> {
    let s = s.trim();
    let mut sc = Scanner::new(s);
    let v = sc.number()?;
    let unit = s[sc.pos..].trim();
    let k = match unit {
        "" | "px" => 1.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        "q" | "Q" => 96.0 / 101.6,
        "pt" => 96.0 / 72.0,
        "pc" => 16.0,
        "em" => 16.0,
        "ex" => 8.0,
        "%" => percent_of / 100.0,
        _ => return None,
    };
    Some(v * k)
}

#[derive(Debug, Clone, PartialEq)]
pub struct PathError(pub usize);

/// Parse SVG path data. On a syntax error the path parsed so far is returned along
/// with the error, matching the SVG rule that rendering stops at the first error.
pub fn path_data(d: &str) -> (BezPath, Option<PathError>) {
    let mut sc = Scanner::new(d);
    let mut path = BezPath::new();
    let mut cur = Point::ORIGIN;
    let mut start = Point::ORIGIN;
    // Reflection points for S/T: only valid when the previous command was C/S or Q/T.
    let mut last_cubic_ctrl: Option<Point> = None;
    let mut last_quad_ctrl: Option<Point> = None;
    let mut cmd: Option<u8> = None;
    let mut has_subpath = false;

    loop {
        if sc.at_end() {
            return (path, None);
        }
        let c = sc.peek().unwrap();
        if c.is_ascii_alphabetic() {
            sc.pos += 1;
            cmd = Some(c);
        } else if let Some(prev) = cmd {
            if !sc.starts_number() {
                return (path, Some(PathError(sc.pos)));
            }
            // Implicit repetition; a repeated moveto becomes lineto.
            cmd = Some(match prev {
                b'M' => b'L',
                b'm' => b'l',
                b'Z' | b'z' => return (path, Some(PathError(sc.pos))),
                p => p,
            });
        } else {
            return (path, Some(PathError(sc.pos)));
        }
        let c = cmd.unwrap();
        let rel = c.is_ascii_lowercase();
        let up = c.to_ascii_uppercase();
        if up != b'M' && !has_subpath {
            if up == b'Z' {
                continue;
            }
            return (path, Some(PathError(sc.pos)));
        }
        macro_rules! num {
            () => {
                match sc.number() {
                    Some(v) => {
                        sc.skip_sep();
                        v
                    }
                    None => return (path, Some(PathError(sc.pos))),
                }
            };
        }
        macro_rules! pt {
            () => {{
                let x = num!();
                let y = num!();
                if rel {
                    Point::new(cur.x + x, cur.y + y)
                } else {
                    Point::new(x, y)
                }
            }};
        }
        let mut cubic_ctrl = None;
        let mut quad_ctrl = None;
        match up {
            b'M' => {
                let p = pt!();
                path.move_to(p);
                cur = p;
                start = p;
                has_subpath = true;
            }
            b'L' => {
                let p = pt!();
                path.line_to(p);
                cur = p;
            }
            b'H' => {
                let x = num!();
                let p = Point::new(if rel { cur.x + x } else { x }, cur.y);
                path.line_to(p);
                cur = p;
            }
            b'V' => {
                let y = num!();
                let p = Point::new(cur.x, if rel { cur.y + y } else { y });
                path.line_to(p);
                cur = p;
            }
            b'C' => {
                let p1 = pt!();
                let p2 = pt!();
                let p3 = pt!();
                path.curve_to(p1, p2, p3);
                cubic_ctrl = Some(p2);
                cur = p3;
            }
            b'S' => {
                let p1 = last_cubic_ctrl.map_or(cur, |c| cur + (cur - c));
                let p2 = pt!();
                let p3 = pt!();
                path.curve_to(p1, p2, p3);
                cubic_ctrl = Some(p2);
                cur = p3;
            }
            b'Q' => {
                let p1 = pt!();
                let p2 = pt!();
                path.quad_to(p1, p2);
                quad_ctrl = Some(p1);
                cur = p2;
            }
            b'T' => {
                let p1 = last_quad_ctrl.map_or(cur, |c| cur + (cur - c));
                let p2 = pt!();
                path.quad_to(p1, p2);
                quad_ctrl = Some(p1);
                cur = p2;
            }
            b'A' => {
                let rx = num!().abs();
                let ry = num!().abs();
                let rot = num!();
                let Some(large) = sc.flag() else { return (path, Some(PathError(sc.pos))) };
                let Some(sweep) = sc.flag() else { return (path, Some(PathError(sc.pos))) };
                let p = pt!();
                let arc = SvgArc {
                    from: cur,
                    to: p,
                    radii: Vec2::new(rx, ry),
                    x_rotation: rot.to_radians(),
                    large_arc: large,
                    sweep,
                };
                match Arc::from_svg_arc(&arc) {
                    Some(a) => {
                        for el in a.append_iter(0.01) {
                            path.push(el);
                        }
                    }
                    // Zero radius or coincident points: a straight line (or nothing).
                    None => {
                        if p != cur {
                            path.line_to(p)
                        }
                    }
                }
                cur = p;
            }
            b'Z' => {
                path.close_path();
                cur = start;
                sc.skip_sep();
            }
            _ => return (path, Some(PathError(sc.pos))),
        }
        last_cubic_ctrl = cubic_ctrl;
        last_quad_ctrl = quad_ctrl;
    }
}

/// Parse an SVG `transform` list. Returns `None` on a syntax error (SVG then
/// ignores the attribute).
pub fn transform_list(s: &str) -> Option<Affine> {
    let mut t = Affine::IDENTITY;
    let mut rest = s.trim();
    while !rest.is_empty() {
        let open = rest.find('(')?;
        let name = rest[..open].trim().trim_start_matches(',').trim();
        let close = rest[open..].find(')')? + open;
        let args = number_list(&rest[open + 1..close]);
        let a = |i: usize| args.get(i).copied();
        let m = match (name, args.len()) {
            ("matrix", 6) => Affine::new([args[0], args[1], args[2], args[3], args[4], args[5]]),
            ("translate", 1) => Affine::translate((args[0], 0.0)),
            ("translate", 2) => Affine::translate((args[0], args[1])),
            ("scale", 1) => Affine::scale(args[0]),
            ("scale", 2) => Affine::scale_non_uniform(args[0], args[1]),
            ("rotate", 1) => Affine::rotate(args[0].to_radians()),
            ("rotate", 3) => {
                let c = Vec2::new(a(1)?, a(2)?);
                Affine::translate(c) * Affine::rotate(args[0].to_radians()) * Affine::translate(-c)
            }
            ("skewX", 1) => Affine::skew(args[0].to_radians().tan(), 0.0),
            ("skewY", 1) => Affine::skew(0.0, args[0].to_radians().tan()),
            _ => return None,
        };
        t *= m;
        rest = rest[close + 1..].trim_start();
    }
    Some(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::PathEl::*;

    #[test]
    fn numbers_compact_forms() {
        assert_eq!(number_list("1.5.5-3e1,4 +2"), vec![1.5, 0.5, -30.0, 4.0, 2.0]);
        assert_eq!(number_list("10e"), vec![10.0]);
    }

    #[test]
    fn lengths() {
        assert_eq!(length("1in", 0.0), Some(96.0));
        assert_eq!(length("72pt", 0.0), Some(96.0));
        assert_eq!(length("25.4mm", 0.0), Some(96.0));
        assert_eq!(length("50%", 200.0), Some(100.0));
        assert_eq!(length(" 12 ", 0.0), Some(12.0));
        assert_eq!(length("12furlongs", 0.0), None);
    }

    #[test]
    fn path_relative_and_implicit() {
        let (p, e) = path_data("m10 10 20 0 0 20zM0,0h5v5H0");
        assert!(e.is_none());
        assert_eq!(
            p.elements(),
            &[
                MoveTo((10., 10.).into()),
                LineTo((30., 10.).into()),
                LineTo((30., 30.).into()),
                ClosePath,
                MoveTo((0., 0.).into()),
                LineTo((5., 0.).into()),
                LineTo((5., 5.).into()),
                LineTo((0., 5.).into()),
            ]
        );
    }

    #[test]
    fn smooth_reflection_only_after_matching_command() {
        // S after L: first control point is the current point.
        let (p, _) = path_data("M0 0 L10 0 S20 10 30 0");
        assert_eq!(p.elements()[2], CurveTo((10., 0.).into(), (20., 10.).into(), (30., 0.).into()));
        // S after C: reflected.
        let (p, _) = path_data("M0 0 C0 10 10 10 10 0 S20 -10 20 0");
        assert_eq!(p.elements()[2], CurveTo((10., -10.).into(), (20., -10.).into(), (20., 0.).into()));
        // T after C: not reflected (quadratic control only).
        let (p, _) = path_data("M0 0 C0 10 10 10 10 0 T20 0");
        assert_eq!(p.elements()[2], QuadTo((10., 0.).into(), (20., 0.).into()));
    }

    #[test]
    fn compact_arc_flags_and_errors() {
        let (p, e) = path_data("M0 0a10 10 0 0110 10");
        assert!(e.is_none());
        let last = p.elements().last().unwrap().end_point().unwrap();
        assert!((last - Point::new(10.0, 10.0)).hypot() < 1e-9);
        let (p, e) = path_data("M0 0 L10 10 X 5");
        assert!(e.is_some());
        assert_eq!(p.elements().len(), 2);
        let (_, e) = path_data("L10 10");
        assert!(e.is_some());
    }

    #[test]
    fn transforms() {
        let t = transform_list("translate(10,20) scale(2)").unwrap();
        assert_eq!(t * Point::new(1.0, 1.0), Point::new(12.0, 22.0));
        let r = transform_list("rotate(90 10 10)").unwrap();
        let p = r * Point::new(20.0, 10.0);
        assert!((p - Point::new(10.0, 20.0)).hypot() < 1e-9);
        assert!(transform_list("rotate(1 2)").is_none());
        assert_eq!(transform_list(""), Some(Affine::IDENTITY));
    }
}
