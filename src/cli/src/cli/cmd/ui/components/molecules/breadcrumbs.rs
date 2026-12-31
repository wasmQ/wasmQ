use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Widget;

use crate::cli::cmd::ui::components::atoms::crumb;

/// Path to the current page
pub struct Breadcrumbs<'a>(pub &'a [&'a str]);

impl Widget for Breadcrumbs<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let mut spans = Vec::new();

        for name in self.0 {
            if !spans.is_empty() {
                spans.push(" ".into());
            }

            spans.push(crumb(name));
        }

        Line::from(spans).render(area, buf);
    }
}
