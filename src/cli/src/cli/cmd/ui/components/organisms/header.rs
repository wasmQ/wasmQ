use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::widgets::Widget;

use crate::cli::cmd::ui::components::molecules::InstanceInfo;

pub struct Header<'a> {
    pub instance: InstanceInfo<'a>,
}

impl Header<'_> {
    pub const HEIGHT: u16 = 1;
}

impl Widget for Header<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        self.instance.render(area, buf);
    }
}
