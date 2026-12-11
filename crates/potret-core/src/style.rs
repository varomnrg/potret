//! The annotation style that potret remembers between captures: one of five preset colours, one of
//! three thicknesses, and whether shapes are filled. A saved value that is missing or not one of the
//! presets falls back to red and 4 point (each field on its own), so a hand-edited or damaged
//! `settings.json` never breaks the capture screen.

use serde::Serialize;
use serde_json::Value;

/// The five preset colours, lowercase `#rrggbb`: red, yellow, green, blue, black.
pub const COLOURS: [&str; 5] = ["#e5383b", "#f6c90e", "#2f9e44", "#1c7ed6", "#111111"];
/// The three thicknesses in points.
pub const SIZES: [u32; 3] = [2, 4, 8];
pub const DEFAULT_COLOUR: &str = COLOURS[0];
pub const DEFAULT_SIZE: u32 = 4;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Style {
    pub colour: String,
    pub size: u32,
    pub filled: bool,
}

impl Default for Style {
    fn default() -> Style {
        Style {
            colour: DEFAULT_COLOUR.to_string(),
            size: DEFAULT_SIZE,
            filled: false,
        }
    }
}

fn colour_of(v: Option<&Value>) -> String {
    v.and_then(Value::as_str)
        .map(str::to_ascii_lowercase)
        .and_then(|c| COLOURS.iter().find(|p| **p == c))
        .map_or_else(|| DEFAULT_COLOUR.to_string(), |p| (*p).to_string())
}

fn size_of(v: Option<&Value>) -> u32 {
    v.and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| SIZES.contains(n))
        .unwrap_or(DEFAULT_SIZE)
}

impl Style {
    /// Read a style from a saved JSON value (the `style` field of `settings.json`), field by field.
    pub fn from_value(v: Option<&Value>) -> Style {
        let field = |k: &str| v.and_then(|o| o.get(k));
        Style {
            colour: colour_of(field("colour")),
            size: size_of(field("size")),
            filled: field("filled").and_then(Value::as_bool).unwrap_or(false),
        }
    }

    /// A style from values the capture screen sends; anything unknown falls back as above.
    pub fn checked(colour: &str, size: u32, filled: bool) -> Style {
        Style {
            colour: colour_of(Some(&Value::from(colour))),
            size: size_of(Some(&Value::from(size))),
            filled,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn red4() -> (String, u32) {
        (DEFAULT_COLOUR.to_string(), DEFAULT_SIZE)
    }

    #[test]
    fn missing_style_is_red_and_4() {
        let s = Style::from_value(None);
        assert_eq!((s.colour, s.size, s.filled), (red4().0, 4, false));
        let s = Style::from_value(Some(&json!({})));
        assert_eq!((s.colour, s.size), red4());
    }

    #[test]
    fn invalid_colour_or_size_falls_back_each_on_its_own() {
        let bad_colours = [
            json!("red"),
            json!("#ff0000"),
            json!(""),
            json!(7),
            json!(null),
            json!(["#e5383b"]),
        ];
        for c in bad_colours {
            let s = Style::from_value(Some(&json!({"colour": c, "size": 8})));
            assert_eq!(s.colour, DEFAULT_COLOUR, "colour {c}");
            assert_eq!(s.size, 8);
        }
        let bad_sizes = [
            json!(3),
            json!(0),
            json!(-4),
            json!(4.5),
            json!("4"),
            json!(null),
            json!(1e12),
        ];
        for z in bad_sizes {
            let s = Style::from_value(Some(&json!({"colour": "#1c7ed6", "size": z})));
            assert_eq!(s.size, DEFAULT_SIZE, "size {z}");
            assert_eq!(s.colour, "#1c7ed6");
        }
        assert_eq!(Style::from_value(Some(&json!("junk"))), Style::default());
    }

    #[test]
    fn valid_values_are_kept_and_colour_case_is_folded() {
        for c in COLOURS {
            for z in SIZES {
                let s = Style::from_value(Some(
                    &json!({"colour": c.to_uppercase(), "size": z, "filled": true}),
                ));
                assert_eq!((s.colour.as_str(), s.size, s.filled), (c, z, true));
            }
        }
        assert_eq!(Style::checked("#2f9e44", 2, true).colour, "#2f9e44");
        assert_eq!(Style::checked("nope", 5, false), Style::default());
    }
}
