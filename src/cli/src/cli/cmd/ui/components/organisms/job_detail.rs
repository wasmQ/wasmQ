use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Stylize};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Paragraph, Row, StatefulWidget, Table, Widget, Wrap};

use wasmq::proto::job::{Job, JobDetails, JobStatus};
use wasmq_secret::references;

use crate::cli::cmd::ui::app::{DetailsCursor, JobScroll, Tab, job_fields};
use crate::cli::cmd::ui::components::atoms::{json, wrap};
use crate::cli::cmd::ui::components::organisms::{JobStats, JobSummary};

/// Narrower than this, the columns become rows
const COLUMNS_MIN_WIDTH: u16 = 100;
/// Width of the keys in the Details panel, and the space after them
const KEY_WIDTH: u16 = 7;

pub struct JobDetail<'a> {
    /// `None` if it no longer exists
    pub job: Option<&'a Job>,
    /// `None` until they arrive
    pub details: Option<&'a Result<JobDetails, String>>,
    pub tab: Tab,
    pub cursor: DetailsCursor,
}

impl StatefulWidget for JobDetail<'_> {
    type State = JobScroll;

    fn render(self, area: Rect, buf: &mut Buffer, scroll: &mut JobScroll) {
        let Some(job) = self.job else {
            Paragraph::new("Job not found")
                .block(Block::bordered())
                .render(area, buf);
            return;
        };

        let columns = area.width >= COLUMNS_MIN_WIDTH;
        let [left, right] = if columns {
            Layout::horizontal([Constraint::Percentage(30), Constraint::Percentage(70)]).areas(area)
        } else {
            [area, area]
        };
        // Values which don't fit continue on the next line, so all can be read
        let value_width = left.width.saturating_sub(2 + KEY_WIDTH);
        let fields = job_fields(job).map(|(key, value)| (key, wrap(value.into(), value_width)));
        let lines: usize = fields.iter().map(|(_, value)| value.len()).sum();
        let details_height = u16::try_from(lines + 2).unwrap_or(u16::MAX);

        let [task, args, permissions, tabs] = if columns {
            let [task, args, permissions] = Layout::vertical([
                Constraint::Length(details_height),
                Constraint::Fill(2),
                Constraint::Fill(1),
            ])
            .areas(left);

            [task, args, permissions, right]
        } else {
            Layout::vertical([
                Constraint::Length(details_height),
                Constraint::Length(6),
                Constraint::Length(6),
                Constraint::Min(0),
            ])
            .areas(area)
        };

        render_fields(fields, self.cursor, task, buf);
        render_args(job, args, buf, &mut scroll.args);
        render_permissions(job, self.details, permissions, buf);
        self.render_tabs(job, tabs, buf, &mut scroll.logs);
    }
}

impl JobDetail<'_> {
    fn render_tabs(&self, job: &Job, area: Rect, buf: &mut Buffer, scroll: &mut Option<usize>) {
        let titles: Vec<Span> = Tab::ALL
            .iter()
            .map(|tab| {
                let title = format!(" {} ", tab.title());

                if *tab == self.tab {
                    title.black().on_cyan()
                } else {
                    title.cyan()
                }
            })
            .collect();
        let block = Block::bordered()
            .border_style(Color::Cyan)
            .title(Line::from(titles));
        let inner = block.inner(area);
        block.render(area, buf);

        let details = match self.details {
            Some(Ok(details)) => details,
            Some(Err(err)) => {
                Paragraph::new(format!("Failed to load: {err}"))
                    .wrap(Wrap { trim: false })
                    .render(inner, buf);
                return;
            }
            None => {
                Paragraph::new("Loading…").render(inner, buf);
                return;
            }
        };

        match self.tab {
            Tab::Logs => render_logs(details, inner, buf, scroll),
            Tab::Stats => JobStats {
                is_running: job.status == JobStatus::Running,
                samples: &details.telemetry.samples,
            }
            .render(inner, buf),
            Tab::Summary => JobSummary {
                job,
                samples: &details.telemetry.samples,
            }
            .render(inner, buf),
        }
    }
}

/// A side panel
fn section(title: &str) -> Block<'_> {
    Block::bordered().title(format!(" {title} ").bold())
}

fn render_fields(
    fields: [(&str, Vec<Line<'static>>); 3],
    cursor: DetailsCursor,
    area: Rect,
    buf: &mut Buffer,
) {
    let mut block = section(if cursor.copied {
        "Details (copied)"
    } else {
        "Details"
    });

    if cursor.row.is_some() {
        block = block.border_style(Color::Yellow);
    }

    let rows = fields.into_iter().enumerate().map(|(index, (key, value))| {
        let height = u16::try_from(value.len()).unwrap_or(u16::MAX);
        let row = Row::new([Text::from(key.yellow()), Text::from(value)]).height(height);

        if cursor.row == Some(index) {
            row.reversed()
        } else {
            row
        }
    });
    let widths = [Constraint::Length(KEY_WIDTH - 1), Constraint::Fill(1)];

    Widget::render(Table::new(rows, widths).block(block), area, buf);
}

fn render_args(job: &Job, area: Rect, buf: &mut Buffer, scroll: &mut u16) {
    let block = section("Arguments");
    let inner = block.inner(area);
    let lines: Vec<Line> = json(&job.args)
        .into_iter()
        .flat_map(|line| wrap(line, inner.width))
        .collect();
    let last = lines.len().saturating_sub(inner.height.into());
    *scroll = (*scroll).min(u16::try_from(last).unwrap_or(u16::MAX));

    Paragraph::new(lines)
        .scroll((*scroll, 0))
        .block(block)
        .render(area, buf);
}

fn render_permissions(
    job: &Job,
    details: Option<&Result<JobDetails, String>>,
    area: Rect,
    buf: &mut Buffer,
) {
    let secrets = references(&job.args)
        .into_iter()
        .map(|name| Row::new(["secret".to_string(), name]));
    let network = details
        .and_then(|details| details.as_ref().ok())
        .into_iter()
        .flat_map(|details| &details.network)
        .map(|endpoint| Row::new(["network".to_string(), endpoint.clone()]));
    let rows: Vec<Row> = secrets.chain(network).collect();

    let table = Table::new(rows, [Constraint::Length(8), Constraint::Fill(1)])
        .header(Row::new(["Type", "Name"]).bold())
        .block(section("Permissions"));
    Widget::render(table, area, buf);
}

fn render_logs(details: &JobDetails, area: Rect, buf: &mut Buffer, scroll: &mut Option<usize>) {
    let telemetry = &details.telemetry;
    let mut lines: Vec<Line> = telemetry
        .logs
        .lines()
        .flat_map(|line| wrap(Line::from(printable(line)), area.width))
        .collect();

    if telemetry.logs_truncated {
        lines.push("Output was too long, the rest was dropped".yellow().into());
    }

    if lines.is_empty() {
        lines.push("No output".dark_gray().into());
    }

    let last = lines.len().saturating_sub(area.height.into());
    let top = scroll.map_or(last, |top| top.min(last));
    *scroll = (top < last).then_some(top);

    let visible: Vec<Line> = lines
        .into_iter()
        .skip(top)
        .take(area.height.into())
        .collect();
    Paragraph::new(visible).render(area, buf);
}

/// Drops terminal escape sequences and other control characters
fn printable(line: &str) -> String {
    let mut output = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            // Such as colors, which end with a letter
            '\u{1b}' if chars.next_if_eq(&'[').is_some() => {
                chars.find(|c| ('@'..='~').contains(c));
            }
            '\t' => output.push_str("    "),
            c if c.is_control() => {}
            c => output.push(c),
        }
    }

    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_escape_sequences() {
        assert_eq!(printable("\u{1b}[31mred\u{1b}[0m\tend\r"), "red    end");
    }
}
