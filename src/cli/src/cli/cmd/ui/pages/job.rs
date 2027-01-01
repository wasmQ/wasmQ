use ratatui::Frame;
use ulid::Ulid;

use super::draw_header;
use crate::cli::cmd::ui::app::{App, DetailsCursor, JobScroll, Tab, View};
use crate::cli::cmd::ui::components::molecules::Breadcrumbs;
use crate::cli::cmd::ui::components::organisms::JobDetail;
use crate::cli::cmd::ui::components::templates::Browser;

const JOB_KEYS: [(&str, &str); 8] = [
    ("[/]", "Tabs"),
    ("tab", "Focus details"),
    ("j/k", "Move/scroll"),
    ("y", "Copy detail"),
    ("J/K", "Scroll args"),
    ("G", "Follow logs"),
    ("esc", "Back"),
    ("q", "Quit"),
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
    draw_header(frame, app, template, &JOB_KEYS);

    let detail = JobDetail {
        job: app.job(id),
        details: app.details(id),
        tab,
        cursor,
    };
    frame.render_stateful_widget(detail, template.body, &mut scroll);
    frame.render_widget(
        Breadcrumbs(&["jobs", &id.to_string()]),
        template.breadcrumbs,
    );

    app.view = View::Job {
        id,
        tab,
        scroll,
        details: cursor,
    };
}
