use std::cmp::Reverse;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::widgets::TableState;
use ulid::Ulid;

use wasmq::proto::job::{Job, JobDetails, JobStatus};

const PAGE: usize = 10;

pub struct Update {
    pub jobs: Result<Vec<Job>, String>,
    pub pid: Option<u32>,
}

pub enum Connection {
    Connecting,
    Connected,
    Disconnected(String),
}

/// Which jobs are listed, by status
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Everything but completed jobs
    Active,
    Completed,
    All,
}

impl Scope {
    pub fn title(self) -> &'static str {
        match self {
            Scope::Active => "active",
            Scope::Completed => "completed",
            Scope::All => "all",
        }
    }

    fn includes(self, status: &JobStatus) -> bool {
        match self {
            Scope::Active => *status != JobStatus::Completed,
            Scope::Completed => *status == JobStatus::Completed,
            Scope::All => true,
        }
    }
}

pub enum View {
    Jobs,
    Job {
        id: Ulid,
        tab: Tab,
        scroll: JobScroll,
        details: DetailsCursor,
    },
}

/// Position in the Details panel of the Job page
#[derive(Debug, Clone, Copy, Default)]
pub struct DetailsCursor {
    /// `None` while the tabs have the focus
    pub row: Option<usize>,
    /// Whether the last key copied the row
    pub copied: bool,
}

/// Rows of the Details panel, as keys and values
pub fn job_fields(job: &Job) -> [(&'static str, String); 3] {
    [
        ("Task", job.task.to_string()),
        ("Job", job.name.clone()),
        ("Job ID", job.id.to_string()),
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Logs,
    Stats,
    Summary,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Logs, Tab::Stats, Tab::Summary];

    pub fn title(self) -> &'static str {
        match self {
            Tab::Logs => "Logs",
            Tab::Stats => "Stats",
            Tab::Summary => "Summary",
        }
    }

    /// The tab `steps` to the right, wrapping around
    fn step(self, steps: usize) -> Tab {
        Self::ALL[(self as usize + steps) % Self::ALL.len()]
    }
}

/// Lines scrolled on the Job page. Rendering limits them to the last line.
#[derive(Debug, Clone, Copy, Default)]
pub struct JobScroll {
    pub args: u16,
    /// `None` follows the end of the logs
    pub logs: Option<usize>,
}

pub struct App {
    pub url: &'static str,
    pub pid: Option<u32>,
    pub connection: Connection,
    pub view: View,
    pub filter: String,
    pub is_typing_filter: bool,
    pub scope: Scope,
    pub table: TableState,
    /// Of the Job which was last opened
    details: Option<(Ulid, Result<JobDetails, String>)>,
    /// Text waiting to be copied
    clipboard: Option<String>,
    /// Newest first
    jobs: Vec<Job>,
    /// Tracked by ID so that the selection stays on its job when the list changes
    selected: Option<Ulid>,
    quit: bool,
}

impl App {
    pub fn new(url: &'static str) -> Self {
        Self {
            url,
            pid: None,
            connection: Connection::Connecting,
            view: View::Jobs,
            filter: String::new(),
            is_typing_filter: false,
            scope: Scope::Active,
            table: TableState::default(),
            details: None,
            clipboard: None,
            jobs: Vec::new(),
            selected: None,
            quit: false,
        }
    }

    pub fn should_quit(&self) -> bool {
        self.quit
    }

    pub fn job(&self, id: Ulid) -> Option<&Job> {
        self.jobs.iter().find(|job| job.id == id)
    }

    pub fn take_clipboard(&mut self) -> Option<String> {
        self.clipboard.take()
    }

    /// The Job whose page is open
    pub fn open_job(&self) -> Option<Ulid> {
        match self.view {
            View::Job { id, .. } => Some(id),
            View::Jobs => None,
        }
    }

    /// `None` until they arrive
    pub fn details(&self, id: Ulid) -> Option<&Result<JobDetails, String>> {
        self.details
            .as_ref()
            .filter(|(of, _)| *of == id)
            .map(|(_, details)| details)
    }

    pub fn on_details(&mut self, id: Ulid, details: Result<JobDetails, String>) {
        self.details = Some((id, details));
    }

    /// Jobs which match the current filters
    pub fn visible_jobs(&self) -> Vec<&Job> {
        let filter = self.filter.to_lowercase();

        self.jobs
            .iter()
            .filter(|job| self.scope.includes(&job.status))
            .filter(|job| {
                [
                    job.id.to_string(),
                    job.name.clone(),
                    job.task.to_string(),
                    job.status.to_string(),
                ]
                .iter()
                .any(|field| field.to_lowercase().contains(&filter))
            })
            .collect()
    }

    pub fn on_update(&mut self, update: Update) {
        self.pid = update.pid;

        match update.jobs {
            Ok(mut jobs) => {
                jobs.sort_by_key(|job| Reverse(job.id));
                self.jobs = jobs;
                self.connection = Connection::Connected;
                self.sync_selection();
            }
            // Keeps the last known jobs on screen
            Err(err) => self.connection = Connection::Disconnected(err),
        }
    }

    pub fn on_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            if key.code == KeyCode::Char('c') {
                self.quit = true;
            }

            return;
        }

        if self.is_typing_filter {
            self.on_filter_key(key.code);
        } else if matches!(self.view, View::Job { .. }) {
            self.on_job_key(key.code);
        } else {
            self.on_jobs_key(key.code);
        }
    }

    fn on_job_key(&mut self, key: KeyCode) {
        let View::Job {
            id,
            tab,
            scroll,
            details,
        } = &mut self.view
        else {
            return;
        };

        details.copied = false;

        if key == KeyCode::Tab {
            details.row = match details.row {
                Some(_) => None,
                None => Some(0),
            };
            return;
        }

        if let Some(row) = &mut details.row {
            let Some(job) = self.jobs.iter().find(|job| job.id == *id) else {
                details.row = None;
                return;
            };
            let fields = job_fields(job);

            match key {
                KeyCode::Down | KeyCode::Char('j') => *row = (*row + 1).min(fields.len() - 1),
                KeyCode::Up | KeyCode::Char('k') => *row = row.saturating_sub(1),
                KeyCode::Char('y') => {
                    self.clipboard = fields.get(*row).map(|(_, value)| value.clone());
                    details.copied = true;
                }
                KeyCode::Char('q') => self.quit = true,
                KeyCode::Esc => self.view = View::Jobs,
                KeyCode::Char(']') => *tab = tab.step(1),
                KeyCode::Char('[') => *tab = tab.step(Tab::ALL.len() - 1),
                _ => {}
            }

            return;
        }

        // Following starts again once rendering reaches the end
        let logs = scroll.logs.unwrap_or(usize::MAX);

        match key {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Esc => self.view = View::Jobs,
            KeyCode::Char(']') => *tab = tab.step(1),
            KeyCode::Char('[') => *tab = tab.step(Tab::ALL.len() - 1),
            KeyCode::Char('J') => scroll.args = scroll.args.saturating_add(1),
            KeyCode::Char('K') => scroll.args = scroll.args.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => scroll.logs = Some(logs.saturating_add(1)),
            KeyCode::Up | KeyCode::Char('k') => scroll.logs = Some(logs.saturating_sub(1)),
            KeyCode::PageDown => scroll.logs = Some(logs.saturating_add(PAGE)),
            KeyCode::PageUp => scroll.logs = Some(logs.saturating_sub(PAGE)),
            KeyCode::Home | KeyCode::Char('g') => scroll.logs = Some(0),
            KeyCode::End | KeyCode::Char('G') => scroll.logs = None,
            _ => {}
        }
    }

    fn on_jobs_key(&mut self, key: KeyCode) {
        let current = self.table.selected().unwrap_or(0);

        match key {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Down | KeyCode::Char('j') => self.select(current.saturating_add(1)),
            KeyCode::Up | KeyCode::Char('k') => self.select(current.saturating_sub(1)),
            KeyCode::PageDown => self.select(current.saturating_add(PAGE)),
            KeyCode::PageUp => self.select(current.saturating_sub(PAGE)),
            KeyCode::Home | KeyCode::Char('g') => self.select(0),
            KeyCode::End | KeyCode::Char('G') => self.select(usize::MAX),
            KeyCode::Char('/') => self.is_typing_filter = true,
            KeyCode::Char('0') => self.toggle_scope(Scope::All),
            KeyCode::Char('1') => self.toggle_scope(Scope::Completed),
            KeyCode::Esc => {
                self.filter.clear();
                self.sync_selection();
            }
            KeyCode::Enter => {
                if let Some(id) = self.selected {
                    self.view = View::Job {
                        id,
                        tab: Tab::Logs,
                        scroll: JobScroll::default(),
                        details: DetailsCursor::default(),
                    };
                }
            }
            _ => {}
        }
    }

    /// Goes back to the active jobs if `scope` is already the listed one
    fn toggle_scope(&mut self, scope: Scope) {
        self.scope = if self.scope == scope {
            Scope::Active
        } else {
            scope
        };
        self.sync_selection();
    }

    fn on_filter_key(&mut self, key: KeyCode) {
        match key {
            KeyCode::Enter => self.is_typing_filter = false,
            KeyCode::Esc => {
                self.is_typing_filter = false;
                self.filter.clear();
            }
            KeyCode::Backspace => {
                self.filter.pop();
            }
            KeyCode::Char(c) => self.filter.push(c),
            _ => {}
        }

        self.sync_selection();
    }

    /// Selects the visible job at `index`, or the last one if it's out of range
    fn select(&mut self, index: usize) {
        let jobs = self.visible_jobs();
        let index = index.min(jobs.len().saturating_sub(1));
        let id = jobs.get(index).map(|job| job.id);

        self.table.select(id.map(|_| index));
        self.selected = id;
    }

    /// Follows the selected job to its new position. If it's gone, selects the
    /// one that took its place.
    fn sync_selection(&mut self) {
        let position = self
            .visible_jobs()
            .iter()
            .position(|job| Some(job.id) == self.selected);

        self.select(position.or(self.table.selected()).unwrap_or(0));
    }
}

#[cfg(test)]
pub mod tests {
    use std::time::SystemTime;

    use serde_json::json;

    use super::*;

    pub fn job(id: u128, name: &str, status: JobStatus) -> Job {
        let task = "wasmq/http@0.1.0".parse().unwrap();
        let mut job = Job::new(name.into(), json!({}), SystemTime::now(), task).unwrap();
        job.id = Ulid(id);
        job.status = status;
        job
    }

    pub fn app(jobs: Vec<Job>) -> App {
        let mut app = App::new("http://localhost:9276");
        app.on_update(Update {
            jobs: Ok(jobs),
            pid: Some(42),
        });
        app
    }

    pub fn press(app: &mut App, keys: &[KeyCode]) {
        for key in keys {
            app.on_key(KeyEvent::from(*key));
        }
    }

    fn names(app: &App) -> Vec<&str> {
        app.visible_jobs()
            .iter()
            .map(|job| job.name.as_str())
            .collect()
    }

    fn selected_name(app: &App) -> Option<&str> {
        Some(app.job(app.selected?)?.name.as_str())
    }

    #[test]
    fn lists_jobs_by_scope() {
        let mut app = app(vec![
            job(1, "old", JobStatus::Failed),
            job(2, "done", JobStatus::Completed),
            job(3, "new", JobStatus::Scheduled),
        ]);
        assert_eq!(names(&app), ["new", "old"]);

        press(&mut app, &[KeyCode::Char('0')]);
        assert_eq!(names(&app), ["new", "done", "old"]);
        press(&mut app, &[KeyCode::Char('1')]);
        assert_eq!(names(&app), ["done"]);
        press(&mut app, &[KeyCode::Char('1')]);
        assert_eq!(names(&app), ["new", "old"]);
    }

    #[test]
    fn selection_follows_the_job_across_updates() {
        let old = job(1, "old", JobStatus::Scheduled);
        let mut app = app(vec![old.clone(), job(2, "new", JobStatus::Scheduled)]);
        press(&mut app, &[KeyCode::Char('j')]);
        assert_eq!(selected_name(&app), Some("old"));

        let newest = job(3, "newest", JobStatus::Scheduled);
        app.on_update(Update {
            jobs: Ok(vec![old, newest.clone()]),
            pid: None,
        });
        assert_eq!(selected_name(&app), Some("old"));

        app.on_update(Update {
            jobs: Ok(vec![newest]),
            pid: None,
        });
        assert_eq!(selected_name(&app), Some("newest"));
        app.on_update(Update {
            jobs: Ok(vec![]),
            pid: None,
        });
        assert_eq!(selected_name(&app), None);
        press(&mut app, &[KeyCode::Char('G'), KeyCode::Enter]);
        assert!(matches!(app.view, View::Jobs));
    }

    #[test]
    fn filter_captures_keys_until_closed() {
        let mut app = app(vec![
            job(1, "greet", JobStatus::Scheduled),
            job(2, "quit", JobStatus::Failed),
        ]);

        // Not just "q", which matches the task's namespace too
        press(
            &mut app,
            &[KeyCode::Char('/'), KeyCode::Char('Q'), KeyCode::Char('u')],
        );
        assert!(!app.should_quit());
        assert_eq!(names(&app), ["quit"]);

        press(&mut app, &[KeyCode::Enter, KeyCode::Esc]);
        assert_eq!(names(&app), ["quit", "greet"]);

        press(&mut app, &[KeyCode::Char('q')]);
        assert!(app.should_quit());
    }

    #[test]
    fn copies_the_selected_detail() {
        let mut app = app(vec![job(1, "greet", JobStatus::Scheduled)]);
        press(&mut app, &[KeyCode::Enter, KeyCode::Char('y')]);
        assert_eq!(app.take_clipboard(), None, "the panel is not focused");

        let down = KeyCode::Down;
        press(&mut app, &[KeyCode::Tab, down, KeyCode::Char('y')]);
        assert_eq!(app.take_clipboard().as_deref(), Some("greet"));

        press(&mut app, &[down, down, KeyCode::Char('y')]);
        assert_eq!(app.take_clipboard(), Some(Ulid(1).to_string()));
    }

    #[test]
    fn keeps_jobs_when_the_connection_is_lost() {
        let mut app = app(vec![job(1, "greet", JobStatus::Scheduled)]);
        app.on_update(Update {
            jobs: Err("refused".into()),
            pid: None,
        });

        assert!(matches!(app.connection, Connection::Disconnected(_)));
        assert_eq!(names(&app), ["greet"]);
    }
}
