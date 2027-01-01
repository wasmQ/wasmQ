use ratatui::Frame;
use ulid::Ulid;

use super::draw_header;
use crate::cli::cmd::ui::app::{App, JobScroll, Tab, View};
use crate::cli::cmd::ui::components::molecules::Breadcrumbs;
use crate::cli::cmd::ui::components::organisms::JobDetail;
use crate::cli::cmd::ui::components::templates::Browser;

const JOB_KEYS: [(&str, &str); 6] = [
    ("[/]", "Tabs"),
    ("j/k", "Scroll logs"),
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
) {
    draw_header(frame, app, template, &JOB_KEYS);

    let detail = JobDetail {
        job: app.job(id),
        details: app.details(id),
        tab,
    };
    frame.render_stateful_widget(detail, template.body, &mut scroll);
    frame.render_widget(
        Breadcrumbs(&["jobs", &id.to_string()]),
        template.breadcrumbs,
    );

    app.view = View::Job { id, tab, scroll };
}
