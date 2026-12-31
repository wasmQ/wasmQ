use std::time::SystemTime;

use tabled::settings::Style;
use tabled::{Table, Tabled};

use wasmq::proto::job::{Job, JobStatus};

pub fn print_table<T: Tabled>(data: Vec<T>) {
    let table = Table::new(data).with(Style::modern()).to_string();
    println!("{table}");
}

/// Time left until a job is due, rounded down to its largest unit
pub fn time_to_execution(job: &Job) -> String {
    if job.status == JobStatus::Completed {
        return "--".to_string();
    }

    let duration = job
        .scheduled_at
        .duration_since(SystemTime::now())
        .unwrap_or_default();

    if duration.as_secs() == 0 {
        return "Due".to_string();
    }

    humantime::format_duration(duration)
        .to_string()
        .split(' ')
        .next()
        .unwrap_or("N/A")
        .to_string()
}
