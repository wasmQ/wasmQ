use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::widgets::Widget;

use crate::cli::cmd::ui::components::molecules::KeyHints;

/// The keys of the page on the left, and the program on the right
pub struct Footer<'a> {
    pub hints: KeyHints<'a>,
}

impl Widget for Footer<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let program = Line::from(vec![
            " wasmq ".black().on_yellow().bold(),
            format!(" v{} ", env!("CARGO_PKG_VERSION")).gray(),
        ]);
        let width = u16::try_from(program.width()).unwrap_or(u16::MAX);
        // The help hint matters more than the program
        let width = width.min(area.width.saturating_sub(KeyHints::HELP_WIDTH));
        let [hints, right] =
            Layout::horizontal([Constraint::Fill(1), Constraint::Length(width)]).areas(area);

        self.hints.render(hints, buf);
        program.render(right, buf);
    }
}
