use ratatui::style::Color;
use ratatui::widgets::Block;

/// Border for a text input
pub fn input_box(is_focused: bool) -> Block<'static> {
    let color = if is_focused {
        Color::Green
    } else {
        Color::DarkGray
    };

    Block::bordered().border_style(color)
}
