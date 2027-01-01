use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Stylize;
use ratatui::widgets::{Paragraph, Row, StatefulWidget, Table, TableState, Widget};
use ulid::Ulid;

use wasmq::proto::job::Job;
use wasmq::proto::task::{TaskDetails, TaskIdentifier};

use super::JobsTable;
use super::job_detail::{render_fields, section};
use crate::cli::cmd::ui::app::{DetailsCursor, task_fields};
use crate::cli::cmd::ui::components::atoms::{panel, wrap};

/// Narrower than this, the columns become rows
const COLUMNS_MIN_WIDTH: u16 = 100;

pub struct TaskDetail<'a> {
    pub id: &'a TaskIdentifier,
    /// `None` until they arrive
    pub details: Option<&'a Result<TaskDetails, String>>,
    pub jobs: Vec<&'a Job>,
    /// `None` stands for the first job
    pub selected: Option<Ulid>,
    pub cursor: DetailsCursor,
}

impl Widget for TaskDetail<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let columns = area.width >= COLUMNS_MIN_WIDTH;
        let [left, right] = if columns {
            Layout::horizontal([Constraint::Percentage(30), Constraint::Percentage(70)]).areas(area)
        } else {
            [area, area]
        };
        // The borders and the keys take 9 columns
        let value_width = left.width.saturating_sub(9);
        let fields =
            task_fields(self.id).map(|(key, value)| (key, wrap(value.into(), value_width)));
        let lines: usize = fields.iter().map(|(_, value)| value.len()).sum();
        let height = u16::try_from(lines + 2).unwrap_or(u16::MAX);

        let [identity, module, jobs] = if columns {
            let [identity, module] =
                Layout::vertical([Constraint::Length(height), Constraint::Fill(1)]).areas(left);

            [identity, module, right]
        } else {
            Layout::vertical([
                Constraint::Length(height),
                Constraint::Length(7),
                Constraint::Min(0),
            ])
            .areas(area)
        };

        render_fields(fields, self.cursor, identity, buf);
        render_module(self.details, module, buf);

        // Only highlighted while the jobs have the focus
        let row = (self.cursor.row.is_none() && !self.jobs.is_empty()).then(|| {
            self.jobs
                .iter()
                .position(|job| Some(job.id) == self.selected)
                .unwrap_or(0)
        });
        let mut state = TableState::default().with_selected(row);
        let table = JobsTable {
            block: panel(format!(" Jobs[{}] ", self.jobs.len())),
            jobs: self.jobs,
            empty_message: "No jobs run this task".to_string(),
        };
        table.render(jobs, buf, &mut state);
    }
}

fn render_module(details: Option<&Result<TaskDetails, String>>, area: Rect, buf: &mut Buffer) {
    let block = section("Module");

    let details = match details {
        Some(Ok(details)) => details,
        Some(Err(err)) => {
            Paragraph::new(format!("Failed to load: {err}"))
                .block(block)
                .render(area, buf);
            return;
        }
        None => {
            Paragraph::new("Loading…").block(block).render(area, buf);
            return;
        }
    };
    let size = Row::new(["size".to_string(), format!("{} bytes", details.size_bytes)]);
    let network = details
        .network
        .iter()
        .map(|endpoint| Row::new(["network".to_string(), endpoint.clone()]));
    let rows = std::iter::once(size).chain(network);
    let table = Table::new(rows, [Constraint::Length(8), Constraint::Fill(1)])
        .header(Row::new(["Type", "Value"]).bold())
        .block(block);

    Widget::render(table, area, buf);
}
