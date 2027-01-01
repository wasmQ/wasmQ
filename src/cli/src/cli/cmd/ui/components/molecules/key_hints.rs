use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};
use ratatui::widgets::Widget;

const HELP: (&str, &str) = ("?", "Help");

/// Key hints on one line, which always ends with the one for the help
pub struct KeyHints<'a>(pub &'a [(&'a str, &'a str)]);

impl KeyHints<'_> {
    /// Columns taken by the help hint, which is ` <?> Help `
    pub const HELP_WIDTH: u16 = 10;
}

impl Widget for KeyHints<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let help = hint(HELP);
        let mut room = usize::from(area.width).saturating_sub(help.iter().map(Span::width).sum());
        let mut spans = Vec::new();

        // Those which don't fit are left for the help
        for keys in self.0 {
            let next = hint(*keys);
            let width = next.iter().map(Span::width).sum();

            let Some(left) = room.checked_sub(width) else {
                break;
            };
            room = left;
            spans.extend(next);
        }

        spans.extend(help);
        Line::from(spans).render(area, buf);
    }
}

fn hint((key, action): (&str, &str)) -> [Span<'static>; 2] {
    [
        format!(" <{key}>").gray().bold(),
        format!(" {action} ").gray(),
    ]
}
