use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::symbols::Marker;
use ratatui::text::Line;
use ratatui::widgets::{Axis, Block, Chart, Dataset, GraphType, Paragraph, Widget};

use wasmq::proto::job::Sample;

/// Usage over time, which keeps growing while the Job runs
pub struct JobStats<'a> {
    pub is_running: bool,
    pub samples: &'a [Sample],
}

impl Widget for JobStats<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let Some(&last) = self.samples.last() else {
            Paragraph::new("No usage was recorded".dark_gray()).render(area, buf);
            return;
        };
        // The latest values while running, and the highest ones afterwards
        let (cpu_percent, memory_bytes, peak) = if self.is_running {
            (last.cpu_percent, last.memory_bytes, "")
        } else {
            (
                self.samples
                    .iter()
                    .map(|s| s.cpu_percent)
                    .fold(0.0, f64::max),
                self.samples
                    .iter()
                    .map(|s| s.memory_bytes)
                    .max()
                    .unwrap_or(0),
                " peak",
            )
        };
        let [cpu, disk, memory, network] = Layout::vertical([Constraint::Fill(1); 4]).areas(area);

        self.chart(
            format!("CPU {cpu_percent:.0}%{peak}"),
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
            format!("Memory {}{peak}", bytes(memory_bytes)),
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
}

impl JobStats<'_> {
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

pub(super) fn bytes(count: u64) -> String {
    match count {
        0..1024 => format!("{count} B"),
        1024..1_048_576 => format!("{:.1} KiB", count as f64 / 1024.0),
        _ => format!("{:.1} MiB", count as f64 / 1_048_576.0),
    }
}
