use ratatui::layout::Alignment;
use ratatui::style::{Color, Stylize};
use ratatui::widgets::Block;

/// Border for a main section
pub fn panel(title: String) -> Block<'static> {
    Block::bordered()
        .border_style(Color::Cyan)
        .title(title.cyan().bold())
        .title_alignment(Alignment::Center)
}
