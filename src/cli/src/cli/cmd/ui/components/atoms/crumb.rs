use ratatui::style::Stylize;
use ratatui::text::Span;

pub fn crumb(name: &str) -> Span<'static> {
    format!(" <{name}> ").black().on_yellow()
}
