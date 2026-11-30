//! Document model and SVG reader/writer for rgdraw, a cross-platform clone of
//! Micrografx Windows Draw 3.0.
//!
//! ```
//! use rgdraw_core::{model::*, svg, Color};
//! use kurbo::Rect;
//!
//! let mut doc = Document::new();
//! let mut style = Style::default();
//! style.fill = Fill::Solid(Color::rgb(255, 200, 0));
//! doc.symbols.push(
//!     Symbol::new(SymbolKind::Rect { rect: Rect::new(10.0, 10.0, 110.0, 60.0), rx: 0.0, ry: 0.0 })
//!         .with_style(style),
//! );
//! let text = svg::write_svg(&doc);
//! let back = svg::read_svg(&text).unwrap().document;
//! assert_eq!(back, doc);
//! ```

pub mod blend;
pub mod color;
pub mod edit;
pub mod guides;
pub mod model;
pub mod palette;
pub mod reshape;
pub mod snap;
pub mod svg;

pub use color::Color;
pub use kurbo;
pub use model::Document;
