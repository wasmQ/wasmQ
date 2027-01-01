use ratatui::Frame;
use ulid::Ulid;

use super::draw_header;
use crate::cli::cmd::ui::app::{App, DetailsCursor, JobScroll, Tab, View};
use crate::cli::cmd::ui::components::organisms::JobDetail;
use crate::cli::cmd::ui::components::templates::Browser;

pub const KEYS: [(&str, &str); 11] = [
    ("[/]", "Switch tab"),
    ("tab", "Focus panels"),
    ("enter", "Open the task"),
    ("j/k", "Move or scroll logs"),
    ("y", "Copy the selected detail"),
    ("esc", "Back"),
    ("q", "Quit"),
    ("J/K", "Scroll arguments"),
    ("pgup/pgdn", "Scroll logs by a page"),
    ("g", "Start of the logs"),
    ("G", "Follow the logs"),
];

pub fn draw(
    frame: &mut Frame,
    app: &mut App,
    template: &Browser,
    id: Ulid,
    tab: Tab,
    mut scroll: JobScroll,
    cursor: DetailsCursor,
) {
    draw_header(frame, app, template);

    let detail = JobDetail {
        job: app.job(id),
        details: app.details(id),
        tab,
        cursor,
    };
    frame.render_stateful_widget(detail, template.body, &mut scroll);

    app.view = View::Job {
        id,
        tab,
        scroll,
        details: cursor,
    };
}
