//! Line height when an author sets `size` and omits `line_height`.
//!
//! The role's rndr typography stores a ratio. A new size keeps that ratio, so
//! a 40px title does not keep the role's 28px line box. An integer
//! `line_height` is already pixels; a float is already a ratio. This module
//! is only the omitted case.

use rndr_ui::{Typography, UiTheme};

/// Ratio of line box to font size for `role`. Unknown and absent roles use reading.
pub(crate) fn role_line_ratio(role: Option<&str>) -> f32 {
    let theme = UiTheme::default();
    let typography = theme.typography(match role.unwrap_or("reading") {
        "label" => Typography::Label,
        "emphasis" => Typography::Emphasis,
        "secondary" => Typography::Secondary,
        "caption" => Typography::Caption,
        "overline" => Typography::Overline,
        "heading" => Typography::Heading,
        "title" => Typography::Title,
        "code" => Typography::Code,
        _ => Typography::Reading,
    });
    typography.line_height.unwrap_or(1.25)
}
