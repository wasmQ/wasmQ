use ratatui::style::Stylize;
use ratatui::text::{Line, Span};

/// A named value
pub fn field<'a>(name: &str, value: Span<'a>) -> Line<'a> {
    Line::from(vec![format!("{name:<9}").yellow(), value])
}
