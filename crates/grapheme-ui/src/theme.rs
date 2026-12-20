//! Author themes from `MirProgram.themes`.
//!
//! A theme token stays a `{ "$theme", "$key" }` reference in the evaluated
//! tree. This book is the light value and the optional dark override. HTML
//! turns each token into a custom property and overrides it under
//! `prefers-color-scheme: dark`. The native projector resolves the same book
//! against the OS appearance.

use grapheme_artifact::mir::MirProgram;
use rndr_core::Color;
use serde_json::Value as JsonValue;

/// Every theme declared by the program.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThemeBook {
    /// Themes in source order.
    pub themes: Vec<AuthorTheme>,
}

/// One `theme Name` block.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthorTheme {
    /// Theme name, as written (`SiteTheme`).
    pub name: String,
    /// Tokens in source order.
    pub tokens: Vec<AuthorToken>,
}

/// One token. `dark`, when set, replaces `value` in the dark appearance.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthorToken {
    /// Token spelling (`ink`, `paper`).
    pub name: String,
    /// Light value. Colors are hex strings; other tokens are scalars.
    pub value: JsonValue,
    /// Dark override of the same type, when the theme declares one.
    pub dark: Option<JsonValue>,
}

/// A token resolved to a light color and the color used when the appearance is dark.
#[cfg(feature = "compiler")]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ThemeColor {
    pub light: Color,
    pub dark: Color,
}

impl ThemeBook {
    /// Themes recorded on `mir`. An empty program yields an empty book.
    pub fn from_mir(mir: &MirProgram) -> Self {
        Self {
            themes: mir
                .themes
                .iter()
                .map(|theme| AuthorTheme {
                    name: theme.name.clone(),
                    tokens: theme
                        .tokens
                        .iter()
                        .map(|token| AuthorToken {
                            name: token.name.clone(),
                            value: token.value.clone(),
                            dark: token.dark.clone(),
                        })
                        .collect(),
                })
                .collect(),
        }
    }

    /// Whether the program declared any theme.
    pub fn is_empty(&self) -> bool {
        self.themes.is_empty()
    }

    #[cfg(feature = "compiler")]
    pub(crate) fn color(&self, theme: &str, key: &str) -> Option<ThemeColor> {
        let token = self.token(theme, key)?;
        let light = parse_color(&token.value)?;
        let dark = token.dark.as_ref().and_then(parse_color).unwrap_or(light);
        Some(ThemeColor { light, dark })
    }

    #[cfg(feature = "compiler")]
    fn token(&self, theme: &str, key: &str) -> Option<&AuthorToken> {
        self.themes
            .iter()
            .find(|item| item.name == theme)?
            .tokens
            .iter()
            .find(|token| token.name == key)
    }

    /// Custom properties for `:root`, and the dark overrides.
    ///
    /// The light block is a list of `name: value` declarations. The dark
    /// block is only the tokens that declare a `dark` value.
    pub(crate) fn css_blocks(&self) -> (String, String) {
        let mut light = String::new();
        let mut dark = String::new();
        for theme in &self.themes {
            for token in &theme.tokens {
                let name = var_name(&theme.name, &token.name);
                light.push_str("  ");
                light.push_str(&name);
                light.push_str(": ");
                light.push_str(&css_value(&token.value));
                light.push_str(";\n");
                if let Some(value) = &token.dark {
                    dark.push_str("    ");
                    dark.push_str(&name);
                    dark.push_str(": ");
                    dark.push_str(&css_value(value));
                    dark.push_str(";\n");
                }
            }
        }
        (light, dark)
    }
}

/// `var(--gr-theme-SiteTheme-ink)`.
pub(crate) fn css_var(theme: &str, key: &str) -> String {
    format!("var({})", var_name(theme, key))
}

fn var_name(theme: &str, key: &str) -> String {
    format!("--gr-theme-{}-{}", ident(theme), ident(key))
}

fn ident(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "token".to_string()
    } else {
        out
    }
}

fn css_value(value: &JsonValue) -> String {
    match value {
        JsonValue::String(text) => {
            if parse_color(value).is_some() {
                text.clone()
            } else {
                format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
            }
        }
        JsonValue::Number(number) => number.to_string(),
        JsonValue::Bool(flag) => flag.to_string(),
        other => format!("\"{}\"", other.to_string().replace('"', "\\\"")),
    }
}

pub(crate) fn parse_color(value: &JsonValue) -> Option<Color> {
    let text = value.as_str()?;
    parse_hex(text)
}

fn parse_hex(text: &str) -> Option<Color> {
    let rest = text.strip_prefix('#')?;
    if !rest.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |start: usize, len: usize| -> Option<f32> {
        let digits = rest.get(start..start + len)?;
        let value = u32::from_str_radix(digits, 16).ok()?;
        let byte = if len == 1 { value * 17 } else { value };
        Some(byte as f32 / 255.0)
    };
    let (r, g, b, a) = match rest.len() {
        3 => (channel(0, 1)?, channel(1, 1)?, channel(2, 1)?, 1.0),
        4 => (
            channel(0, 1)?,
            channel(1, 1)?,
            channel(2, 1)?,
            channel(3, 1)?,
        ),
        6 => (channel(0, 2)?, channel(2, 2)?, channel(4, 2)?, 1.0),
        8 => (
            channel(0, 2)?,
            channel(2, 2)?,
            channel(4, 2)?,
            channel(6, 2)?,
        ),
        _ => return None,
    };
    Some(Color::rgba(r, g, b, a))
}
