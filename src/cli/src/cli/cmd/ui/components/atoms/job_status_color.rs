use ratatui::style::Color;

use wasmq::proto::job::JobStatus;

pub fn job_status_color(status: &JobStatus) -> Color {
    match status {
        JobStatus::Claimed | JobStatus::Running => Color::Green,
        JobStatus::Pending | JobStatus::Scheduled => Color::Cyan,
        JobStatus::Failed => Color::Red,
        JobStatus::Completed | JobStatus::Cancelled => Color::DarkGray,
    }
}
