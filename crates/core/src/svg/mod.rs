//! SVG, the native file format.
//!
//! See `docs/FORMAT.md` for the mapping between Draw symbols and SVG elements.

pub mod css;
pub mod parse;
mod read;
mod write;

pub use read::{read_svg, ReadError, ReadResult};
pub use write::{path_d, write_svg, write_svg_points};

pub const NS_SVG: &str = "http://www.w3.org/2000/svg";
pub const NS_XLINK: &str = "http://www.w3.org/1999/xlink";
/// Namespace for Draw-specific attributes. A URN, so it never resolves to anything.
pub const NS_DRAW: &str = "urn:drawclone:svg:1";

/// Coordinates: 3 decimals of a px is 1/96000 inch, far below anything visible.
pub(crate) fn fmt_num(v: f64) -> String {
    trim(format!("{:.3}", v))
}

/// Unitless coefficients (matrix terms, gradient positions, opacities): 6 decimals.
pub(crate) fn fmt_coef(v: f64) -> String {
    trim(format!("{:.6}", v))
}

fn trim(s: String) -> String {
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    if s == "-0" {
        "0".into()
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn number_format() {
        assert_eq!(fmt_num(1.0), "1");
        assert_eq!(fmt_num(-0.0001), "0");
        assert_eq!(fmt_num(2.50), "2.5");
        assert_eq!(fmt_num(1234.5678), "1234.568");
        assert_eq!(fmt_coef(std::f64::consts::FRAC_1_SQRT_2), "0.707107");
    }
}
