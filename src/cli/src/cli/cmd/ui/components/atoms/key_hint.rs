use ratatui::style::Stylize;
use ratatui::text::Line;

pub fn key_hint<'a>(key: &str, action: &'a str) -> Line<'a> {
    Line::from(vec![
        format!("{:<8}", format!("<{key}>")).blue().bold(),
        action.gray(),
    ])
}
