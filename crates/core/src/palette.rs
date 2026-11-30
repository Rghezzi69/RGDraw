//! Palette files (Colors > Open Palette / Save Palette).
//!
//! Draw 3's own palette format is not documented, so we use the GIMP palette format
//! (`.gpl`), a plain-text format that GIMP, Inkscape and Krita all read and write.

use crate::color::Color;

/// Write a palette as GIMP `.gpl` text.
pub fn write_gpl(name: &str, colors: &[Color]) -> String {
    let mut s = String::from("GIMP Palette\n");
    s.push_str(&format!("Name: {}\nColumns: 16\n#\n", name.replace('\n', " ")));
    for c in colors {
        s.push_str(&format!("{:3} {:3} {:3}\t{}\n", c.r, c.g, c.b, c.to_hex()));
    }
    s
}

/// Read a GIMP `.gpl` palette. Lines that aren't colours are skipped.
pub fn read_gpl(text: &str) -> Result<Vec<Color>, String> {
    let mut lines = text.lines();
    if lines.next().map(|l| l.trim_start_matches('\u{feff}').trim()) != Some("GIMP Palette") {
        return Err("not a GIMP palette (first line must be 'GIMP Palette')".into());
    }
    let mut out = Vec::new();
    for line in lines {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') || l.starts_with("Name:") || l.starts_with("Columns:") {
            continue;
        }
        let mut it = l.split_whitespace();
        let mut ch = || it.next().and_then(|v| v.parse::<u8>().ok());
        if let (Some(r), Some(g), Some(b)) = (ch(), ch(), ch()) {
            out.push(Color::rgb(r, g, b));
        }
    }
    if out.is_empty() {
        return Err("palette contains no colours".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let p = crate::color::default_palette();
        assert_eq!(read_gpl(&write_gpl("Test", &p)).unwrap(), p);
    }

    #[test]
    fn reads_gimp_output() {
        let t = "GIMP Palette\nName: Web\nColumns: 4\n#\n  0   0   0\tBlack\n255 255 255 White\nbad line\n";
        assert_eq!(read_gpl(t).unwrap(), vec![Color::BLACK, Color::WHITE]);
        assert!(read_gpl("JASC-PAL\n").is_err());
    }
}
