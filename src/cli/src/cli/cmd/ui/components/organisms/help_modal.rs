use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Rect};
use ratatui::style::Stylize;
use ratatui::widgets::{Clear, Row, Table, Widget};

use crate::cli::cmd::ui::components::atoms::panel;

const KEY_WIDTH: u16 = 10;

/// Every key of a page, in the center of the area
pub struct HelpModal<'a>(pub &'a [(&'a str, &'a str)]);

impl Widget for HelpModal<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        // The header row and the borders
        let height = u16::try_from(self.0.len() + 3).unwrap_or(u16::MAX);
        let area = area.centered(Constraint::Max(50), Constraint::Max(height));
        let rows = self
            .0
            .iter()
            .map(|(key, action)| Row::new([key.blue().bold(), action.gray()]));
        let table = Table::new(rows, [Constraint::Length(KEY_WIDTH), Constraint::Fill(1)])
            .header(Row::new(["Key", "Description"]).bold())
            .block(panel(" Help ".to_string()));

        Clear.render(area, buf);
        Widget::render(table, area, buf);
    }
}
