use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::widgets::{Paragraph, StatefulWidget, Widget};
use ulid::Ulid;

use wasmq::proto::job::Job;

use crate::cli::cmd::ui::components::atoms::panel;

pub struct JobDetail<'a> {
    pub id: Ulid,
    /// `None` if it no longer exists
    pub job: Option<&'a Job>,
}

impl StatefulWidget for JobDetail<'_> {
    /// Lines scrolled. Rendering limits it to the last line.
    type State = u16;

    fn render(self, area: Rect, buf: &mut Buffer, scroll: &mut u16) {
        let text = match self.job.map(serde_json::to_string_pretty) {
            Some(Ok(json)) => json,
            Some(Err(err)) => format!("Failed to display job: {err}"),
            None => "Job not found".to_string(),
        };
        let visible = area.height.saturating_sub(2) as usize;
        let last = text.lines().count().saturating_sub(visible);
        *scroll = (*scroll).min(u16::try_from(last).unwrap_or(u16::MAX));

        Paragraph::new(text)
            .scroll((*scroll, 0))
            .block(panel(format!(" Job({}) ", self.id)))
            .render(area, buf);
    }
}
