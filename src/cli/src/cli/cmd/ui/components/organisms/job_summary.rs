use std::time::SystemTime;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::widgets::{Paragraph, Widget, Wrap};

use wasmq::proto::job::{Job, JobResult, JobStatus, Sample};

use super::job_stats::bytes;
use crate::cli::cmd::ui::components::atoms::field;

/// Outcome and totals of a finished Job
pub struct JobSummary<'a> {
    pub job: &'a Job,
    pub samples: &'a [Sample],
}

impl Widget for JobSummary<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let job = self.job;

        if !matches!(
            job.status,
            JobStatus::Completed | JobStatus::Failed | JobStatus::Cancelled
        ) {
            Paragraph::new("Job hasn't completed yet").render(area, buf);
            return;
        }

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
