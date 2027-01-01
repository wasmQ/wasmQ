use ratatui::Frame;
use ulid::Ulid;

use wasmq::proto::task::TaskIdentifier;

use super::draw_header;
use crate::cli::cmd::ui::app::{App, DetailsCursor, View};
use crate::cli::cmd::ui::components::organisms::TaskDetail;
use crate::cli::cmd::ui::components::templates::Browser;

pub const KEYS: [(&str, &str); 6] = [
    ("enter", "View job"),
    ("tab", "Focus details"),
    ("j/k", "Move"),
    ("y", "Copy the selected detail"),
    ("esc", "Back"),
    ("q", "Quit"),
];

pub fn draw(
    frame: &mut Frame,
    app: &mut App,
    template: &Browser,
    id: TaskIdentifier,
    selected: Option<Ulid>,
    cursor: DetailsCursor,
) {
    draw_header(frame, app, template);

    let detail = TaskDetail {
        id: &id,
        details: app.task_details(&id),
        jobs: app.jobs_of(&id),
        selected,
        cursor,
    };
    frame.render_widget(detail, template.body);

    app.view = View::Task {
        id,
        selected,
        details: cursor,
    };
}
