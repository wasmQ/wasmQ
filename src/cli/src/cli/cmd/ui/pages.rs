//! Pages: fill a template with components, using the state of the [`App`]

mod job;
mod jobs;

use ratatui::Frame;

use super::app::{App, View};
use super::components::molecules::{FilterPrompt, InstanceInfo, KeyHints};
use super::components::organisms::Header;
use super::components::templates::Browser;

pub fn draw(frame: &mut Frame, app: &mut App) {
    let has_prompt = app.is_typing_filter || !app.filter.is_empty();
    let template = Browser::new(frame.area(), has_prompt);

    if has_prompt {
        draw_prompt(frame, app, &template);
    }

    match app.view {
        View::Jobs => jobs::draw(frame, app, &template),
        View::Job { id, scroll } => job::draw(frame, app, &template, id, scroll),
    }
}

fn draw_header(frame: &mut Frame, app: &App, template: &Browser, keys: &[(&str, &str)]) {
    let header = Header {
        instance: InstanceInfo {
            url: app.url,
            connection: &app.connection,
            pid: app.pid,
        },
        hints: KeyHints(keys),
    };

    frame.render_widget(header, template.header);
}

fn draw_prompt(frame: &mut Frame, app: &App, template: &Browser) {
    let prompt = FilterPrompt {
        filter: &app.filter,
        is_focused: app.is_typing_filter,
    };

    if let Some(position) = prompt.cursor(template.prompt) {
        frame.set_cursor_position(position);
    }

    frame.render_widget(prompt, template.prompt);
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::KeyCode;

    use wasmq::proto::job::JobStatus;

    use super::super::app::Update;
    use super::super::app::tests::{app, job, press};
    use super::*;

    fn render(app: &mut App, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| draw(frame, app)).unwrap();
        terminal.backend().to_string()
    }

    #[test]
    fn lists_jobs_and_opens_one() {
        let mut app = app(vec![job(1, "greet", JobStatus::Scheduled)]);

        let screen = render(&mut app, 130, 20);
        for text in ["Jobs(active)[1]", "greet", "scheduled", "0/3", "connected"] {
            assert!(screen.contains(text), "{text} is missing in:\n{screen}");
        }

        press(&mut app, &[KeyCode::Enter, KeyCode::Char('G')]);
        let screen = render(&mut app, 130, 12);
        assert!(screen.contains("claimed_by"), "{screen}");
        assert!(matches!(app.view, View::Job { scroll, .. } if scroll < 100));
    }

    #[test]
    fn explains_how_to_start_when_disconnected() {
        let mut app = App::new("http://localhost:6283");
        app.on_update(Update {
            jobs: Err("refused".into()),
            pid: None,
        });

        let screen = render(&mut app, 130, 20);
        assert!(screen.contains("wasmq run --detach"), "{screen}");
    }

    #[test]
    fn fits_any_terminal_size() {
        let mut app = app(vec![job(1, "greet", JobStatus::Scheduled)]);
        press(&mut app, &[KeyCode::Char('/')]);

        for (width, height) in [(1, 1), (10, 3), (40, 8), (300, 80)] {
            render(&mut app, width, height);
        }
    }
}
