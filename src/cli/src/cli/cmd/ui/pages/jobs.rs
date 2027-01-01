use ratatui::Frame;
use ratatui::style::Color;
use ratatui::widgets::Block;

use super::draw_header;
use crate::cli::cmd::ui::app::{App, Connection, MainTab};
use crate::cli::cmd::ui::components::atoms::tabs;
use crate::cli::cmd::ui::components::organisms::{JobsTable, TasksTable};
use crate::cli::cmd::ui::components::templates::Browser;

const JOBS_KEYS: [(&str, &str); 10] = [
    ("[/]", "Switch tab"),
    ("enter", "View"),
    ("j/k", "Move"),
    ("/", "Filter"),
    ("esc", "Clear filter"),
    ("1", "Completed jobs"),
    ("0", "All jobs"),
    ("q", "Quit"),
    ("pgup/pgdn", "Move by a page"),
    ("g/G", "First or last job"),
];

const TASKS_KEYS: [(&str, &str); 8] = [
    ("[/]", "Switch tab"),
    ("enter", "View"),
    ("j/k", "Move"),
    ("/", "Filter"),
    ("esc", "Clear filter"),
    ("q", "Quit"),
    ("pgup/pgdn", "Move by a page"),
    ("g/G", "First or last task"),
];

pub fn keys(tab: MainTab) -> &'static [(&'static str, &'static str)] {
    match tab {
        MainTab::Jobs => &JOBS_KEYS,
        MainTab::Tasks => &TASKS_KEYS,
    }
}

pub fn draw(frame: &mut Frame, app: &mut App, template: &Browser) {
    let empty_message = match &app.connection {
        Connection::Connecting => "Connecting…".to_string(),
        Connection::Connected => "No jobs found".to_string(),
        Connection::Disconnected(err) => format!(
            "No instance of wasmq at {}. Start one with `wasmq run --detach`.\n\n{err}",
            app.url
        ),
    };
    let is_jobs = app.tab == MainTab::Jobs;
    let jobs = app.visible_jobs();
    let tasks = app.visible_tasks();
    let titles = tabs([
        (
            format!("Jobs({})[{}]", app.scope.title(), jobs.len()),
            is_jobs,
        ),
        (format!("Tasks[{}]", tasks.len()), !is_jobs),
    ]);
    let block = Block::bordered().border_style(Color::Cyan).title(titles);

    draw_header(frame, app, template);

    match app.tab {
        MainTab::Jobs => {
            let table = JobsTable {
                jobs,
                block,
                empty_message,
            };
            let mut state = app.table;
            frame.render_stateful_widget(table, template.body, &mut state);
            app.table = state;
        }
        MainTab::Tasks => {
            let table = TasksTable { tasks, block };
            let mut state = app.task_table;
            frame.render_stateful_widget(table, template.body, &mut state);
            app.task_table = state;
        }
    }
}
