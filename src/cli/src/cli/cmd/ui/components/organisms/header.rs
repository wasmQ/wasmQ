use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::widgets::Widget;

use crate::cli::cmd::ui::components::atoms::Logo;
use crate::cli::cmd::ui::components::molecules::{InstanceInfo, KeyHints};

const KEY_HINTS_WIDTH: u16 = 54;

pub struct Header<'a> {
    pub instance: InstanceInfo<'a>,
    pub hints: KeyHints<'a>,
}

impl Header<'_> {
    pub const HEIGHT: u16 = Logo::HEIGHT;
}

impl Widget for Header<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let [instance, hints, logo] = Layout::horizontal([
            Constraint::Fill(1),
            Constraint::Length(KEY_HINTS_WIDTH),
            Constraint::Length(Logo::WIDTH),
        ])
        .areas(area);

        self.instance.render(instance, buf);
        self.hints.render(hints, buf);
        Logo.render(logo, buf);
    }
}
