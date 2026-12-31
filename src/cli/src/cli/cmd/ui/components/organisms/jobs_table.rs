use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Constraint, Rect};
use ratatui::style::Style;
use ratatui::widgets::{Paragraph, Row, StatefulWidget, Table, TableState, Widget, Wrap};

use wasmq::proto::job::Job;

use crate::cli::cmd::ui::components::atoms::panel;
use crate::cli::cmd::ui::components::molecules::job_row;

const JOB_COLUMNS: [(&str, Constraint); 7] = [
    ("ID", Constraint::Length(26)),
    ("NAME", Constraint::Fill(2)),
    ("STATUS", Constraint::Length(9)),
    ("TASK", Constraint::Fill(2)),
    ("RESULT", Constraint::Length(7)),
    ("ATTEMPTS", Constraint::Length(8)),
    ("TTE", Constraint::Length(8)),
];

pub struct JobsTable<'a> {
    pub jobs: Vec<&'a Job>,
    /// Which jobs are listed, such as "all"
    pub scope: &'a str,
    /// Shown in place of the table when there are no jobs
    pub empty_message: String,
}

impl StatefulWidget for JobsTable<'_> {
    type State = TableState;

    fn render(self, area: Rect, buf: &mut Buffer, state: &mut TableState) {
        let panel = panel(format!(" Jobs({})[{}] ", self.scope, self.jobs.len()));

        if self.jobs.is_empty() {
            Paragraph::new(self.empty_message)
                .alignment(Alignment::Center)
                .wrap(Wrap { trim: true })
                .block(panel)
                .render(area, buf);
            return;
        }

        let header = Row::new(JOB_COLUMNS.map(|(name, _)| name));
        let table = Table::new(
            self.jobs.into_iter().map(job_row),
            JOB_COLUMNS.map(|(_, width)| width),
        )
        .header(header.style(Style::new().white().bold()))
        .row_highlight_style(Style::new().reversed())
        .block(panel);

        StatefulWidget::render(table, area, buf, state);
    }
}
