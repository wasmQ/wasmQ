use ratatui::style::Stylize;
use ratatui::text::{Line, Span};

/// Titles of tabs, with the open one highlighted
pub fn tabs(titles: impl IntoIterator<Item = (String, bool)>) -> Line<'static> {
    let spans: Vec<Span> = titles
        .into_iter()
        .map(|(title, is_open)| {
            let title = format!(" {title} ");

            if is_open {
                title.black().on_cyan()
            } else {
                title.cyan()
            }
        })
        .collect();

    Line::from(spans)
}
