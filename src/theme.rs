use std::path::Path;

use ratatui::style::Color;
/// The subset of Omarchy's theme palette OmaRock uses. Colors are stored as
/// RGB so the terminal output follows the live theme even when the terminal's
/// ANSI palette is something else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    pub light: bool,
    pub background: Color,
    pub darker_bg: Color,
    pub foreground: Color,
    pub muted: Color,
    pub accent: Color,
    pub selection: Color,
    pub red: Color,
    pub green: Color,
    pub yellow: Color,
    pub blue: Color,
    pub magenta: Color,
    pub cyan: Color,
    pub orange: Color,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            light: false,
            background: rgb(0x1c, 0x1e, 0x26),
            darker_bg: rgb(0x15, 0x17, 0x1d),
            foreground: rgb(0xcb, 0xce, 0xd0),
            muted: rgb(0x6f, 0x6f, 0x70),
            accent: rgb(0xff, 0xd6, 0x0a),
            selection: rgb(0x2e, 0x30, 0x3e),
            red: rgb(0xe9, 0x56, 0x78),
            green: rgb(0x29, 0xd3, 0x98),
            yellow: rgb(0xfa, 0xc2, 0x9a),
            blue: rgb(0x26, 0xbb, 0xd9),
            magenta: rgb(0xee, 0x64, 0xac),
            cyan: rgb(0x59, 0xe1, 0xe3),
            orange: rgb(0xfa, 0xb7, 0x95),
        }
    }
}

fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::Rgb(r, g, b)
}

impl Theme {
    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::from_toml_str(&text).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn from_toml_str(text: &str) -> Result<Self, String> {
        let value: toml::Value = toml::from_str(text).map_err(|e| e.to_string())?;
        let table = value
            .as_table()
            .ok_or_else(|| "theme is not a table".to_string())?;
        let fallback = Self::default();
        let get = |names: &[&str]| -> Option<Color> {
            names
                .iter()
                .find_map(|name| table.get(*name).and_then(toml_str))
                .and_then(|s| parse_hex(&s))
        };

        let background = get(&["background", "bg"]).unwrap_or(fallback.background);
        let foreground = get(&["foreground", "fg"]).unwrap_or(fallback.foreground);
        let light = table
            .get("mode")
            .and_then(toml_str)
            .is_some_and(|m| m.eq_ignore_ascii_case("light"))
            || luminance(background).is_some_and(|l| l > 0.5);

        let accent = get(&["accent"])
            .or_else(|| get(&["blue"]))
            .unwrap_or(fallback.accent);

        Ok(Self {
            light,
            background,
            // Omarchy themes spell these as full `*_background` keys, while
            // older/theme-driven configs sometimes use the short aliases.
            darker_bg: get(&[
                "darker_bg",
                "darker_background",
                "dark_background",
                "dark_bg",
            ])
            .unwrap_or(fallback.darker_bg),
            foreground,
            muted: get(&["muted", "dark_foreground", "dark_fg"]).unwrap_or(fallback.muted),
            accent,
            selection: get(&["selection", "lighter_background", "lighter_bg"])
                .unwrap_or(fallback.selection),
            red: get(&["red", "color1"]).unwrap_or(fallback.red),
            green: get(&["green", "color2"]).unwrap_or(fallback.green),
            yellow: get(&["yellow", "color3"]).unwrap_or(fallback.yellow),
            blue: get(&["blue", "color4"]).unwrap_or(fallback.blue),
            magenta: get(&["magenta", "color5"]).unwrap_or(fallback.magenta),
            cyan: get(&["cyan", "color6"]).unwrap_or(fallback.cyan),
            orange: get(&["orange", "bright_yellow"]).unwrap_or(fallback.orange),
        })
    }

    /// Text color that stays readable on top of an accent-colored block.
    pub fn on_accent(&self) -> Color {
        match luminance(self.accent) {
            Some(l) if l > 0.55 => rgb(0x12, 0x14, 0x18),
            _ => rgb(0xf7, 0xf7, 0xf2),
        }
    }

    /// A slightly stronger background for the now-playing bar and headers.
    pub fn panel_bg(&self) -> Color {
        self.darker_bg
    }

    pub fn error(&self) -> Color {
        self.red
    }

    pub fn ok(&self) -> Color {
        self.green
    }

    pub fn warning(&self) -> Color {
        self.yellow
    }
}

fn toml_str(value: &toml::Value) -> Option<String> {
    value.as_str().map(|s| s.trim().to_string())
}

fn parse_hex(value: &str) -> Option<Color> {
    let hex = value.trim().strip_prefix('#')?;
    match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1].repeat(2), 16).ok()?;
            let g = u8::from_str_radix(&hex[1..2].repeat(2), 16).ok()?;
            let b = u8::from_str_radix(&hex[2..3].repeat(2), 16).ok()?;
            Some(rgb(r, g, b))
        }
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some(rgb(r, g, b))
        }
        8 => {
            // #RRGGBBAA: terminal colors ignore alpha, so use the RGB part.
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some(rgb(r, g, b))
        }
        _ => None,
    }
}

fn luminance(color: Color) -> Option<f64> {
    let Color::Rgb(r, g, b) = color else {
        return None;
    };
    let channel = |c: u8| {
        let c = c as f64 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    Some(0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_is_the_dark_omarock_palette() {
        let theme = Theme::load(Path::new("/definitely/not/a/theme.toml"));
        assert_eq!(theme, Theme::default());
        assert!(!theme.light);
    }

    #[test]
    fn parses_omarchy_theme_keys_and_comments() {
        let source = r##"
            # comment
            mode = "dark"
            accent = "#26BBD9"
            foreground = "#CBCED0"
            background = "#1C1E26"
            muted = "#6F6F70"
            selection = "#2E303E"
            red = "#E95678"
        "##;
        let theme = Theme::from_toml_str(source).unwrap();
        assert_eq!(theme.accent, rgb(0x26, 0xbb, 0xd9));
        assert_eq!(theme.background, rgb(0x1c, 0x1e, 0x26));
        assert_eq!(theme.muted, rgb(0x6f, 0x6f, 0x70));
        assert_eq!(theme.red, rgb(0xe9, 0x56, 0x78));
        assert!(!theme.light);
    }

    #[test]
    fn detects_light_themes_from_background() {
        let source = r##"
            accent = "#1e66f5"
            foreground = "#4c4f69"
            background = "#eff1f5"
            selection = "#ccd0da"
        "##;
        let theme = Theme::from_toml_str(source).unwrap();
        assert!(theme.light);
        assert_eq!(theme.on_accent(), rgb(0xf7, 0xf7, 0xf2));
    }

    #[test]
    fn parses_omarchy_background_and_foreground_aliases() {
        let source = r##"
            background = "#0b1b2b"
            dark_background = "#09141b"
            darker_background = "#061018"
            lighter_background = "#11304e"
            foreground = "#b9b6a7"
            dark_foreground = "#667286"
            accent = "#2b5e8f"
        "##;
        let theme = Theme::from_toml_str(source).unwrap();
        assert_eq!(theme.darker_bg, rgb(0x06, 0x10, 0x18));
        assert_eq!(theme.selection, rgb(0x11, 0x30, 0x4e));
        assert_eq!(theme.muted, rgb(0x66, 0x72, 0x86));
    }

    #[test]
    fn parses_short_hex_and_ignores_garbage() {
        assert_eq!(parse_hex("#abc"), Some(rgb(0xaa, 0xbb, 0xcc)));
        assert_eq!(parse_hex("not a colour"), None);
        let theme = Theme::from_toml_str("accent = \"oops\"\n").unwrap();
        assert_eq!(theme, Theme::default());
    }
}
