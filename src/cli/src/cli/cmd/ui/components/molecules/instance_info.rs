use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::widgets::{Paragraph, Widget};

use crate::cli::cmd::ui::app::Connection;
use crate::cli::cmd::ui::components::atoms::field;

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

        Paragraph::new(vec![
            field("Server:", self.url.white()),
            field("Status:", status),
            field("PID:", pid.white()),
            field("Version:", env!("CARGO_PKG_VERSION").white()),
        ])
        .render(area, buf);
    }
}
