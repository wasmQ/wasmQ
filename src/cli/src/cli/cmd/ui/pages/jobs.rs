use ratatui::Frame;

use super::draw_header;
use crate::cli::cmd::ui::app::{App, Connection};
use crate::cli::cmd::ui::components::molecules::Breadcrumbs;
use crate::cli::cmd::ui::components::organisms::JobsTable;
use crate::cli::cmd::ui::components::templates::Browser;

const JOBS_KEYS: [(&str, &str); 6] = [
    ("j/k", "Move"),
    ("enter", "View"),
    ("/", "Filter"),
    ("esc", "Clear filter"),
    ("a", "Toggle completed"),
    ("q", "Quit"),
];

pub fn draw(frame: &mut Frame, app: &mut App, template: &Browser) {
    let empty_message = match &app.connection {
        Connection::Connecting => "Connecting…".to_string(),
        Connection::Connected => "No jobs found".to_string(),
        Connection::Disconnected(err) => format!(
            "No instance of wasmq at {}. Start one with `wasmq run --detach`.\n\n{err}",
            app.url
        ),
    };
    let table = JobsTable {
        jobs: app.visible_jobs(),
        scope: if app.show_completed { "all" } else { "active" },
        empty_message,
    };
    let mut state = app.table;

    draw_header(frame, app, template, &JOBS_KEYS);
    frame.render_stateful_widget(table, template.body, &mut state);
    frame.render_widget(Breadcrumbs(&["jobs"]), template.breadcrumbs);

    app.table = state;
}
