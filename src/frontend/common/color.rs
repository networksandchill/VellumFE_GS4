//! Frontend-agnostic color representation.
//!
//! This module provides UI-agnostic color types that can be converted to
//! TUI-specific (ratatui) or GUI-specific (egui/iced) color representations.

/// Represents a color in RGB format with optional alpha channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    /// Create a new RGB color
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Create a color from hex string (e.g., "#FF5733")
    pub fn from_hex(hex: &str) -> Option<Self> {
        let hex = hex.trim_start_matches('#');
        if hex.len() != 6 {
            return None;
        }

        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;

        Some(Self::rgb(r, g, b))
    }

    /// Convert to hex string
    pub fn to_hex(&self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    // ANSI 256-color palette (standard terminal colors)
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    pub const RED: Self = Self::rgb(255, 0, 0);
    pub const GREEN: Self = Self::rgb(0, 255, 0);
    pub const YELLOW: Self = Self::rgb(255, 255, 0);
    pub const BLUE: Self = Self::rgb(0, 0, 255);
    pub const MAGENTA: Self = Self::rgb(255, 0, 255);
    pub const CYAN: Self = Self::rgb(0, 255, 255);
    pub const GRAY: Self = Self::rgb(128, 128, 128);
    pub const DARK_GRAY: Self = Self::rgb(64, 64, 64);
    pub const LIGHT_RED: Self = Self::rgb(255, 128, 128);
    pub const LIGHT_GREEN: Self = Self::rgb(128, 255, 128);
    pub const LIGHT_YELLOW: Self = Self::rgb(255, 255, 128);
    pub const LIGHT_BLUE: Self = Self::rgb(128, 128, 255);
    pub const LIGHT_MAGENTA: Self = Self::rgb(255, 128, 255);
    pub const LIGHT_CYAN: Self = Self::rgb(128, 255, 255);
    pub const WHITE: Self = Self::rgb(255, 255, 255);

    // Common UI colors
    pub const TRANSPARENT: Self = Self::rgb(0, 0, 0); // Will be handled specially in rendering
}

// The web protocol serializes colors as CSS hex strings ("#rrggbb",
// lowercase) rather than as an {r, g, b} struct, so browsers can use the
// value directly in styles (docs/mobile-web-frontend-plan.md).
impl serde::Serialize for Color {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b))
    }
}

impl<'de> serde::Deserialize<'de> for Color {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s: String = serde::Deserialize::deserialize(deserializer)?;
        Self::from_hex(&s)
            .ok_or_else(|| serde::de::Error::custom(format!("invalid hex color: {s:?}")))
    }
}

/// Parse a color string that can be:
/// - A hex code: "#RRGGBB" or "RRGGBB"
/// - A standard color name: "red", "blue", "green", etc.
/// Returns the color as a hex string if successful
pub fn parse_color_flexible(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed == "-" {
        return None;
    }

    // Try hex code first
    let hex_input = trimmed.trim_start_matches('#');
    if hex_input.len() == 6 && hex_input.chars().all(|c| c.is_ascii_hexdigit()) {
        return Some(format!("#{}", hex_input.to_lowercase()));
    }

    // Try standard color names (case-insensitive)
    let color_lower = trimmed.to_lowercase();
    let rgb = match color_lower.as_str() {
        // Basic ANSI colors
        "black" => Some((0, 0, 0)),
        "red" => Some((205, 0, 0)),
        "green" => Some((0, 205, 0)),
        "yellow" => Some((205, 205, 0)),
        "blue" => Some((0, 0, 205)),
        "magenta" | "purple" => Some((205, 0, 205)),
        "cyan" => Some((0, 205, 205)),
        "gray" | "grey" => Some((192, 192, 192)),
        "white" => Some((255, 255, 255)),

        // Light variants
        "darkgray" | "darkgrey" | "dark_gray" | "dark_grey" => Some((128, 128, 128)),
        "lightred" | "light_red" => Some((255, 102, 102)),
        "lightgreen" | "light_green" | "lime" => Some((144, 238, 144)),
        "lightyellow" | "light_yellow" => Some((255, 255, 102)),
        "lightblue" | "light_blue" => Some((173, 216, 230)),
        "lightmagenta" | "light_magenta" | "pink" => Some((255, 119, 255)),
        "lightcyan" | "light_cyan" => Some((224, 255, 255)),

        // Extended web colors
        "orange" => Some((255, 165, 0)),
        "brown" => Some((165, 42, 42)),
        "maroon" => Some((128, 0, 0)),
        "olive" => Some((128, 128, 0)),
        "navy" => Some((0, 0, 128)),
        "teal" => Some((0, 128, 128)),
        "aqua" => Some((0, 255, 255)),
        "fuchsia" => Some((255, 0, 255)),
        "silver" => Some((192, 192, 192)),
        "gold" => Some((255, 215, 0)),
        "coral" => Some((255, 127, 80)),
        "salmon" => Some((250, 128, 114)),
        "violet" => Some((238, 130, 238)),
        "indigo" => Some((75, 0, 130)),
        "crimson" => Some((220, 20, 60)),
        "turquoise" => Some((64, 224, 208)),
        "tan" => Some((210, 180, 140)),
        "khaki" => Some((240, 230, 140)),
        "beige" => Some((245, 245, 220)),
        "ivory" => Some((255, 255, 240)),
        "azure" => Some((240, 255, 255)),
        "lavender" => Some((230, 230, 250)),
        "plum" => Some((221, 160, 221)),
        "orchid" => Some((218, 112, 214)),
        "peru" => Some((205, 133, 63)),
        "sienna" => Some((160, 82, 45)),
        "chocolate" => Some((210, 105, 30)),
        "tomato" => Some((255, 99, 71)),
        "firebrick" => Some((178, 34, 34)),
        "darkred" | "dark_red" => Some((139, 0, 0)),
        "darkgreen" | "dark_green" => Some((0, 100, 0)),
        "darkblue" | "dark_blue" => Some((0, 0, 139)),
        "darkcyan" | "dark_cyan" => Some((0, 139, 139)),
        "darkmagenta" | "dark_magenta" => Some((139, 0, 139)),
        "darkorange" | "dark_orange" => Some((255, 140, 0)),
        "darkviolet" | "dark_violet" => Some((148, 0, 211)),
        "deeppink" | "deep_pink" => Some((255, 20, 147)),
        "deepskyblue" | "deep_sky_blue" => Some((0, 191, 255)),
        "dodgerblue" | "dodger_blue" => Some((30, 144, 255)),
        "forestgreen" | "forest_green" => Some((34, 139, 34)),
        "hotpink" | "hot_pink" => Some((255, 105, 180)),
        "limegreen" | "lime_green" => Some((50, 205, 50)),
        "mediumblue" | "medium_blue" => Some((0, 0, 205)),
        "mediumvioletred" | "medium_violet_red" => Some((199, 21, 133)),
        "midnightblue" | "midnight_blue" => Some((25, 25, 112)),
        "royalblue" | "royal_blue" => Some((65, 105, 225)),
        "seagreen" | "sea_green" => Some((46, 139, 87)),
        "skyblue" | "sky_blue" => Some((135, 206, 235)),
        "slateblue" | "slate_blue" => Some((106, 90, 205)),
        "slategray" | "slate_gray" | "slategrey" | "slate_grey" => Some((112, 128, 144)),
        "springgreen" | "spring_green" => Some((0, 255, 127)),
        "steelblue" | "steel_blue" => Some((70, 130, 180)),
        "yellowgreen" | "yellow_green" => Some((154, 205, 50)),
        _ => None,
    };

    rgb.map(|(r, g, b)| format!("#{:02x}{:02x}{:02x}", r, g, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    // ===========================================
    // Color struct construction tests
    // ===========================================

    #[test]
    fn test_color_rgb_construction() {
        let color = Color::rgb(100, 150, 200);
        assert_eq!(color.r, 100);
        assert_eq!(color.g, 150);
        assert_eq!(color.b, 200);
    }

    #[test]
    fn test_color_rgb_min_values() {
        let color = Color::rgb(0, 0, 0);
        assert_eq!(color, Color::BLACK);
    }

    #[test]
    fn test_color_rgb_max_values() {
        let color = Color::rgb(255, 255, 255);
        assert_eq!(color, Color::WHITE);
    }

    // ===========================================
    // Color constants tests
    // ===========================================

    #[test]
    fn test_color_constants_basic() {
        assert_eq!(Color::RED, Color::rgb(255, 0, 0));
        assert_eq!(Color::GREEN, Color::rgb(0, 255, 0));
        assert_eq!(Color::BLUE, Color::rgb(0, 0, 255));
    }

    #[test]
    fn test_color_constants_black_white() {
        assert_eq!(Color::BLACK, Color::rgb(0, 0, 0));
        assert_eq!(Color::WHITE, Color::rgb(255, 255, 255));
    }

    #[test]
    fn test_color_constants_secondary() {
        assert_eq!(Color::YELLOW, Color::rgb(255, 255, 0));
        assert_eq!(Color::MAGENTA, Color::rgb(255, 0, 255));
        assert_eq!(Color::CYAN, Color::rgb(0, 255, 255));
    }

    #[test]
    fn test_color_constants_gray() {
        assert_eq!(Color::GRAY, Color::rgb(128, 128, 128));
        assert_eq!(Color::DARK_GRAY, Color::rgb(64, 64, 64));
    }

    #[test]
    fn test_color_constants_light_variants() {
        assert_eq!(Color::LIGHT_RED, Color::rgb(255, 128, 128));
        assert_eq!(Color::LIGHT_GREEN, Color::rgb(128, 255, 128));
        assert_eq!(Color::LIGHT_YELLOW, Color::rgb(255, 255, 128));
        assert_eq!(Color::LIGHT_BLUE, Color::rgb(128, 128, 255));
        assert_eq!(Color::LIGHT_MAGENTA, Color::rgb(255, 128, 255));
        assert_eq!(Color::LIGHT_CYAN, Color::rgb(128, 255, 255));
    }

    #[test]
    fn test_color_transparent() {
        // TRANSPARENT is black (0,0,0) - handled specially in rendering
        assert_eq!(Color::TRANSPARENT, Color::rgb(0, 0, 0));
    }

    // ===========================================
    // Hex conversion tests
    // ===========================================

    #[test]
    fn test_from_hex_with_hash() {
        let color = Color::from_hex("#FF5733").unwrap();
        assert_eq!(color.r, 255);
        assert_eq!(color.g, 87);
        assert_eq!(color.b, 51);
    }

    #[test]
    fn test_from_hex_without_hash() {
        let color = Color::from_hex("FF5733").unwrap();
        assert_eq!(color.r, 255);
        assert_eq!(color.g, 87);
        assert_eq!(color.b, 51);
    }

    #[test]
    fn test_from_hex_lowercase() {
        let color = Color::from_hex("#ff5733").unwrap();
        assert_eq!(color.r, 255);
        assert_eq!(color.g, 87);
        assert_eq!(color.b, 51);
    }

    #[test]
    fn test_from_hex_mixed_case() {
        let color = Color::from_hex("#Ff5733").unwrap();
        assert_eq!(color.r, 255);
        assert_eq!(color.g, 87);
        assert_eq!(color.b, 51);
    }

    #[test]
    fn test_from_hex_black() {
        let color = Color::from_hex("#000000").unwrap();
        assert_eq!(color, Color::BLACK);
    }

    #[test]
    fn test_from_hex_white() {
        let color = Color::from_hex("#FFFFFF").unwrap();
        assert_eq!(color, Color::WHITE);
    }

    #[test]
    fn test_from_hex_too_short() {
        assert!(Color::from_hex("#FFF").is_none());
        assert!(Color::from_hex("ABC").is_none());
    }

    #[test]
    fn test_from_hex_too_long() {
        assert!(Color::from_hex("#FF5733FF").is_none());
        assert!(Color::from_hex("FF5733FF").is_none());
    }

    #[test]
    fn test_from_hex_invalid_characters() {
        assert!(Color::from_hex("#GGGGGG").is_none());
        assert!(Color::from_hex("#ZZZZZZ").is_none());
        assert!(Color::from_hex("#12345G").is_none());
    }

    #[test]
    fn test_from_hex_empty() {
        assert!(Color::from_hex("").is_none());
        assert!(Color::from_hex("#").is_none());
    }

    #[test]
    fn test_to_hex_uppercase() {
        let color = Color::rgb(255, 87, 51);
        assert_eq!(color.to_hex(), "#FF5733");
    }

    #[test]
    fn test_to_hex_padded() {
        let color = Color::rgb(1, 2, 3);
        assert_eq!(color.to_hex(), "#010203");
    }

    #[test]
    fn test_to_hex_black() {
        assert_eq!(Color::BLACK.to_hex(), "#000000");
    }

    #[test]
    fn test_to_hex_white() {
        assert_eq!(Color::WHITE.to_hex(), "#FFFFFF");
    }

    #[test]
    fn test_hex_round_trip() {
        let original = Color::rgb(128, 64, 32);
        let hex = original.to_hex();
        let parsed = Color::from_hex(&hex).unwrap();
        assert_eq!(original, parsed);
    }

    // ===========================================
    // Serde (web protocol) tests
    // ===========================================

    #[test]
    fn test_serialize_as_css_hex() {
        let json = serde_json::to_string(&Color::rgb(255, 87, 51)).unwrap();
        assert_eq!(json, "\"#ff5733\"");
    }

    #[test]
    fn test_serde_json_round_trip() {
        let original = Color::rgb(1, 2, 3);
        let json = serde_json::to_string(&original).unwrap();
        let back: Color = serde_json::from_str(&json).unwrap();
        assert_eq!(original, back);
    }

    #[test]
    fn test_deserialize_rejects_invalid_hex() {
        assert!(serde_json::from_str::<Color>("\"#12345\"").is_err());
        assert!(serde_json::from_str::<Color>("\"not-a-color\"").is_err());
    }

    // ===========================================
    // NamedColor tests
    // ===========================================

    // ===========================================
    // Indexed color tests (ANSI 256-color palette)
    // ===========================================

    // ===========================================
    // From trait tests
    // ===========================================

    // ===========================================
    // Trait implementation tests
    // ===========================================

    #[test]
    fn test_color_clone() {
        let color = Color::rgb(100, 150, 200);
        let cloned = color.clone();
        assert_eq!(color, cloned);
    }

    #[test]
    fn test_color_copy() {
        let color = Color::rgb(100, 150, 200);
        let copied = color; // Copy happens here
        assert_eq!(color, copied); // Original still accessible
    }

    #[test]
    fn test_color_debug() {
        let color = Color::rgb(255, 0, 0);
        let debug_str = format!("{:?}", color);
        assert!(debug_str.contains("255"));
        assert!(debug_str.contains("0"));
    }

    #[test]
    fn test_color_hash() {
        use std::collections::HashSet;
        let mut set = HashSet::new();
        set.insert(Color::RED);
        set.insert(Color::GREEN);
        set.insert(Color::BLUE);
        assert_eq!(set.len(), 3);
        assert!(set.contains(&Color::RED));
    }
}
