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
        View::Job {
            id,
            tab,
            scroll,
            details,
        } => job::draw(frame, app, &template, id, tab, scroll, details),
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

    use wasmq::proto::job::{JobDetails, JobStatus, JobTelemetry, Sample};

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

        press(&mut app, &[KeyCode::Enter]);
        let screen = render(&mut app, 130, 24);
        for text in [
            "Arguments",
            "Permissions",
            "wasmq/http@0.1.0",
            "Logs",
            "Stats",
        ] {
            assert!(screen.contains(text), "{text} is missing in:\n{screen}");
        }
    }

    #[test]
    fn shows_details_of_a_job_on_any_width() {
        let mut running = job(1, "greet", JobStatus::Running);
        running.args = serde_json::json!({ "key": "$secret.api_key", "count": 3 });
        let id = running.id;
        let mut app = app(vec![running]);
        press(&mut app, &[KeyCode::Enter]);
        app.on_details(
            id,
            Ok(JobDetails {
                telemetry: JobTelemetry {
                    logs: (0..100).map(|n| format!("line {n}\n")).collect(),
                    logs_truncated: false,
                    samples: vec![Sample::default()],
                },
                network: vec!["smtp.test:587".into()],
            }),
        );

        for width in [140, 60] {
            let screen = render(&mut app, width, 40);
            for text in [
                "\"count\"",
                "secret",
                "api_key",
                "network",
                "smtp.test:587",
                "line 99",
            ] {
                assert!(screen.contains(text), "{text} is missing in:\n{screen}");
            }
        }

        press(&mut app, &[KeyCode::Char('g')]);
        assert!(render(&mut app, 140, 40).contains("line 0"));
        press(&mut app, &[KeyCode::Char(']')]);
        let screen = render(&mut app, 140, 50);
        for text in ["CPU", "Memory", "Disk", "Network"] {
            assert!(screen.contains(text), "{text} is missing in:\n{screen}");
        }

        press(&mut app, &[KeyCode::Char(']')]);
        let screen = render(&mut app, 140, 40);
        assert!(screen.contains("Job hasn't completed yet"), "{screen}");

        let mut finished = app.job(id).unwrap().clone();
        finished.status = JobStatus::Completed;
        app.on_update(Update {
            jobs: Ok(vec![finished]),
            pid: None,
        });
        let screen = render(&mut app, 140, 40);
        assert!(screen.contains("Attempts:"), "{screen}");

        press(&mut app, &[KeyCode::Char('[')]);
        let screen = render(&mut app, 140, 50);
        for text in ["CPU 0% peak", "Memory 0 B peak"] {
            assert!(screen.contains(text), "{text} is missing in:\n{screen}");
        }

        press(&mut app, &[KeyCode::Char('[')]);
        assert!(render(&mut app, 140, 40).contains("line 0"));
        for (width, height) in [(1, 1), (10, 3), (99, 12), (300, 80)] {
            render(&mut app, width, height);
        }
    }

    #[test]
    fn explains_how_to_start_when_disconnected() {
        let mut app = App::new("http://localhost:9276");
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
