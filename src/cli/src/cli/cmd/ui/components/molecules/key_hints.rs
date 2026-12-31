use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::widgets::{Paragraph, Widget};

use crate::cli::cmd::ui::components::atoms::key_hint;

/// Key hints in two columns, filling the first one before the second
pub struct KeyHints<'a>(pub &'a [(&'a str, &'a str)]);

impl Widget for KeyHints<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let columns = Layout::horizontal([Constraint::Fill(1), Constraint::Fill(1)]).split(area);
        let rows = area.height.max(1) as usize;

        for (column, hints) in columns.iter().zip(self.0.chunks(rows)) {
            let lines: Vec<_> = hints
                .iter()
                .map(|(key, action)| key_hint(key, action))
                .collect();
            Paragraph::new(lines).render(*column, buf);
        }
    }
}
