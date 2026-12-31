use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Widget};

use crate::cli::cmd::ui::components::atoms::input_box;

pub struct FilterPrompt<'a> {
    pub filter: &'a str,
    pub is_focused: bool,
}

impl FilterPrompt<'_> {
    pub const HEIGHT: u16 = 3;

    /// Where to place the cursor when rendered in `area`, if focused
    pub fn cursor(&self, area: Rect) -> Option<Position> {
        let x = area.x + 1 + self.text().width() as u16;

        self.is_focused
            .then(|| Position::new(x.min(area.right().saturating_sub(2)), area.y + 1))
    }

    fn text(&self) -> Line<'static> {
        Line::from(format!("/{}", self.filter))
    }
}

impl Widget for FilterPrompt<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        Paragraph::new(self.text())
            .block(input_box(self.is_focused))
            .render(area, buf);
    }
}
