use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Widget};

const LOGO: [&str; 4] = [
    r"__ __ ____ _ ___ _ __  __ _ ",
    r"\ V  V / _` (_-<| '  \/ _` |",
    r" \_/\_/\__,_/__/|_|_|_\__, |",
    r"                         |_|",
];

pub struct Logo;

impl Logo {
    pub const WIDTH: u16 = LOGO[0].len() as u16;
    pub const HEIGHT: u16 = LOGO.len() as u16;
}

impl Widget for Logo {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let lines: Vec<Line> = LOGO
            .iter()
            .map(|line| line.yellow().bold().into())
            .collect();
        Paragraph::new(lines).render(area, buf);
    }
}
