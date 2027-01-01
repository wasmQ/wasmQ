use std::time::SystemTime;

use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::symbols::Marker;
use ratatui::text::Line;
use ratatui::widgets::{Axis, Block, Chart, Dataset, GraphType, Paragraph, Widget, Wrap};

use wasmq::proto::job::{Job, JobResult, JobStatus, Sample};

use crate::cli::cmd::ui::components::atoms::field;

/// Charts while the Job runs, and a summary otherwise
pub struct JobStats<'a> {
    pub job: &'a Job,
    pub samples: &'a [Sample],
}

impl Widget for JobStats<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if self.job.status == JobStatus::Running {
            self.render_charts(area, buf);
        } else {
            self.render_summary(area, buf);
        }
    }
}

impl JobStats<'_> {
    fn render_charts(&self, area: Rect, buf: &mut Buffer) {
        let last = self.samples.last().copied().unwrap_or_default();
        let [cpu, disk, memory, network] = Layout::vertical([Constraint::Fill(1); 4]).areas(area);

        self.chart(
            format!("CPU {:.0}%", last.cpu_percent),
            Color::Green,
            |sample| sample.cpu_percent,
            |max| format!("{max:.0}%"),
        )
        .render(cpu, buf);
        // Tasks get no filesystem
        self.chart(
            "Disk 0 B (Tasks have no filesystem)".to_string(),
            Color::Yellow,
            |_| 0.0,
            |max| bytes(max as u64),
        )
        .render(disk, buf);
        self.chart(
            format!("Memory {}", bytes(last.memory_bytes)),
            Color::Magenta,
            |sample| sample.memory_bytes as f64,
            |max| bytes(max as u64),
        )
        .render(memory, buf);
        self.chart(
            format!("Network {} (HTTP bodies)", bytes(last.network_bytes)),
            Color::Blue,
            |sample| sample.network_bytes as f64,
            |max| bytes(max as u64),
        )
        .render(network, buf);
    }

    fn chart(
        &self,
        title: String,
        color: Color,
        value: impl Fn(&Sample) -> f64,
        label: impl Fn(f64) -> String,
    ) -> impl Widget {
        let points: Vec<(f64, f64)> = self
            .samples
            .iter()
            .map(|sample| (sample.elapsed_ms as f64 / 1000.0, value(sample)))
            .collect();
        let seconds = points.last().map_or(0.0, |point| point.0).max(1.0);
        let max = points.iter().map(|point| point.1).fold(1.0, f64::max);

        OwnedChart {
            title,
            color,
            points,
            seconds,
            max,
            max_label: label(max),
        }
    }

    fn render_summary(&self, area: Rect, buf: &mut Buffer) {
        let job = self.job;
        let last = self.samples.last().copied().unwrap_or_default();
        let peak = self.samples.iter().map(|s| s.memory_bytes).max();
        let duration = job
            .started_at
            .zip(job.completed_at)
            .and_then(|(start, end): (SystemTime, SystemTime)| end.duration_since(start).ok());
        let mut lines = vec![
            field("Status:", job.status.to_string().into()),
            field(
                "Attempts:",
                format!("{}/{}", job.attempts, job.max_attempts).into(),
            ),
        ];

        if self.samples.is_empty() {
            lines.push("No usage was recorded".dark_gray().into());
        } else {
            let elapsed = duration.map_or(last.elapsed_ms, |d| d.as_millis() as u64);
            lines.extend([
                field(
                    "Duration:",
                    format!("{:.1}s", elapsed as f64 / 1000.0).into(),
                ),
                field("CPU:", format!("{} ms", last.cpu_ms).into()),
                field(
                    "Memory:",
                    format!("{} peak", bytes(peak.unwrap_or(0))).into(),
                ),
                field("Disk:", "none, Tasks have no filesystem".into()),
                field(
                    "Network:",
                    format!("{} of HTTP bodies", bytes(last.network_bytes)).into(),
                ),
            ]);
        }

        match &job.result {
            Some(JobResult::Success(value)) => {
                lines.push(field("Output:", value.to_string().into()))
            }
            Some(JobResult::Failure(error)) => lines.push(field("Error:", error.clone().red())),
            None => {}
        }

        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .render(area, buf);
    }
}

/// A line over time, from zero
struct OwnedChart {
    title: String,
    color: Color,
    points: Vec<(f64, f64)>,
    seconds: f64,
    max: f64,
    max_label: String,
}

impl Widget for OwnedChart {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let dataset = Dataset::default()
            .marker(Marker::Braille)
            .graph_type(GraphType::Line)
            .style(Style::new().fg(self.color))
            .data(&self.points);
        let x_labels: [Line; 2] = ["0s".into(), format!("{:.0}s", self.seconds).into()];
        let y_labels: [Line; 2] = ["0".into(), self.max_label.into()];

        Chart::new(vec![dataset])
            .block(Block::bordered().title(self.title.fg(self.color)))
            .x_axis(Axis::default().bounds([0.0, self.seconds]).labels(x_labels))
            .y_axis(Axis::default().bounds([0.0, self.max]).labels(y_labels))
            .render(area, buf);
    }
}

fn bytes(count: u64) -> String {
    match count {
        0..1024 => format!("{count} B"),
        1024..1_048_576 => format!("{:.1} KiB", count as f64 / 1024.0),
        _ => format!("{:.1} MiB", count as f64 / 1_048_576.0),
    }
}
