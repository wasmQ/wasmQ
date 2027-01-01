use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::widgets::Widget;

use crate::cli::cmd::ui::app::Connection;

/// Which instance the UI is connected to
pub struct InstanceInfo<'a> {
    pub url: &'a str,
    pub connection: &'a Connection,
    pub pid: Option<u32>,
}

impl Widget for InstanceInfo<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let status = match self.connection {
            Connection::Connecting => "connecting".yellow(),
            Connection::Connected => "connected".green(),
            Connection::Disconnected(_) => "disconnected".red(),
        };
        let pid = self.pid.map_or("n/a".to_string(), |pid| pid.to_string());

        Line::from(vec![
            " Server: ".yellow(),
            self.url.white(),
            "  Status: ".yellow(),
            status,
            "  PID: ".yellow(),
            pid.white(),
        ])
        .render(area, buf);
    }
}
