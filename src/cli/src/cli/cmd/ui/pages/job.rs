use ratatui::Frame;
use ulid::Ulid;

use super::draw_header;
use crate::cli::cmd::ui::app::{App, View};
use crate::cli::cmd::ui::components::molecules::Breadcrumbs;
use crate::cli::cmd::ui::components::organisms::JobDetail;
use crate::cli::cmd::ui::components::templates::Browser;

const JOB_KEYS: [(&str, &str); 3] = [("j/k", "Scroll"), ("esc", "Back"), ("q", "Quit")];

pub fn draw(frame: &mut Frame, app: &mut App, template: &Browser, id: Ulid, scroll: u16) {
    let detail = JobDetail {
        id,
        job: app.job(id),
    };
    let mut scroll = scroll;

    draw_header(frame, app, template, &JOB_KEYS);
    frame.render_stateful_widget(detail, template.body, &mut scroll);
    frame.render_widget(Breadcrumbs(&["jobs", "job"]), template.breadcrumbs);

    app.view = View::Job { id, scroll };
}
