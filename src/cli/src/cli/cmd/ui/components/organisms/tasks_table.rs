use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Constraint, Rect};
use ratatui::style::Style;
use ratatui::widgets::{Block, Paragraph, Row, StatefulWidget, Table, TableState, Widget};

use chrono::{DateTime, Local};

use wasmq::proto::task::TaskSummary;

pub struct TasksTable<'a> {
    pub tasks: Vec<&'a TaskSummary>,
    pub block: Block<'static>,
}

impl StatefulWidget for TasksTable<'_> {
    type State = TableState;

    fn render(self, area: Rect, buf: &mut Buffer, state: &mut TableState) {
        if self.tasks.is_empty() {
            Paragraph::new("No tasks found")
                .alignment(Alignment::Center)
                .block(self.block)
                .render(area, buf);
            return;
        }

        let rows = self.tasks.iter().map(|task| {
            Row::new([
                task.id.namespace.clone(),
                task.id.name.clone(),
                task.id.version.to_string(),
                task.uploaded_at.map_or("N/A".to_string(), |time| {
                    DateTime::<Local>::from(time)
                        .format("%Y-%m-%d %H:%M")
                        .to_string()
                }),
            ])
        });
        let widths = [
            Constraint::Fill(1),
            Constraint::Fill(2),
            Constraint::Length(12),
            Constraint::Length(16),
        ];
        let table = Table::new(rows, widths)
            .header(
                Row::new(["NAMESPACE", "NAME", "VERSION", "UPLOADED"])
                    .style(Style::new().white().bold()),
            )
            .row_highlight_style(Style::new().reversed())
            .block(self.block);

        StatefulWidget::render(table, area, buf, state);
    }
}
