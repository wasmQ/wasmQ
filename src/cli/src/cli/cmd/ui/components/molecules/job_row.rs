use ratatui::widgets::Row;

use wasmq::proto::job::Job;

use crate::cli::cmd::ui::components::atoms::job_status_color;
use crate::cli::utils::display::time_to_execution;

/// Cells are in the order of the columns of `JobsTable`
pub fn job_row(job: &Job) -> Row<'static> {
    Row::new([
        job.id.to_string(),
        job.name.clone(),
        job.status.to_string(),
        job.task.to_string(),
        job.result
            .as_ref()
            .map_or("N/A".to_string(), |result| result.to_string()),
        format!("{}/{}", job.attempts, job.max_attempts),
        time_to_execution(job),
    ])
    .style(job_status_color(&job.status))
}
