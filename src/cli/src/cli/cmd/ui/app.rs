use std::cmp::Reverse;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::widgets::TableState;
use ulid::Ulid;

use wasmq::proto::job::{Job, JobDetails, JobStatus};
use wasmq::proto::task::{TaskDetails, TaskIdentifier, TaskSummary};

const PAGE: usize = 10;

pub struct Update {
    pub jobs: Result<Vec<Job>, String>,
    /// `None` if they could not be listed
    pub tasks: Option<Vec<TaskSummary>>,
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
    All,
    Completed,
}

impl Scope {
    pub fn title(self) -> &'static str {
        match self {
            Scope::Completed => "completed",
            Scope::All => "all",
        }
    }

    fn includes(self, status: &JobStatus) -> bool {
        match self {
            Scope::Completed => *status == JobStatus::Completed,
            Scope::All => true,
        }
    }
}

/// Tabs of the main page
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainTab {
    Jobs,
    Tasks,
}

/// A page of its own, whose details are polled while it's open
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Open {
    Job(Ulid),
    Task(TaskIdentifier),
}

pub enum Details {
    Job(Ulid, Result<JobDetails, String>),
    Task(TaskIdentifier, Result<TaskDetails, String>),
}

pub enum View {
    /// The tabs listing jobs and tasks
    Main,
    Task {
        id: TaskIdentifier,
        /// `None` stands for the newest job
        selected: Option<Ulid>,
        details: DetailsCursor,
    },
    Job {
        id: Ulid,
        tab: Tab,
        scroll: JobScroll,
        details: DetailsCursor,
    },
}

/// Position in the focusable panels at the side of a Job or Task page. On the
/// Job page, the first row is the Task panel and the rest are the details.
#[derive(Debug, Clone, Copy, Default)]
pub struct DetailsCursor {
    /// `None` while the tabs have the focus
    pub row: Option<usize>,
    /// Whether the last key copied the row
    pub copied: bool,
}

/// Rows of the Details panel of a task
pub fn task_fields(id: &TaskIdentifier) -> [(&'static str, String); 4] {
    [
        ("Task", id.to_string()),
        ("Space", id.namespace.clone()),
        ("Name", id.name.clone()),
        ("Ver.", id.version.to_string()),
    ]
}

/// Rows of the Details panel, as keys and values
pub fn job_fields(job: &Job) -> [(&'static str, String); 4] {
    [
        ("Task", job.task.to_string()),
        ("Job", job.name.clone()),
        ("Job ID", job.id.to_string()),
        ("Status", job.status.to_string()),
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
    pub tab: MainTab,
    pub task_table: TableState,
    tasks: Vec<TaskSummary>,
    /// Pages to go back to, the latest last
    back: Vec<View>,
    selected_task: Option<TaskIdentifier>,
    task_details: Option<(TaskIdentifier, Result<TaskDetails, String>)>,
    pub filter: String,
    pub is_typing_filter: bool,
    pub show_help: bool,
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
            view: View::Main,
            tab: MainTab::Jobs,
            task_table: TableState::default(),
            tasks: Vec::new(),
            back: Vec::new(),
            selected_task: None,
            task_details: None,
            filter: String::new(),
            is_typing_filter: false,
            show_help: false,
            scope: Scope::All,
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

    /// The page which is open
    pub fn open(&self) -> Option<Open> {
        match &self.view {
            View::Job { id, .. } => Some(Open::Job(*id)),
            View::Task { id, .. } => Some(Open::Task(id.clone())),
            View::Main => None,
        }
    }

    /// `None` until they arrive
    pub fn details(&self, id: Ulid) -> Option<&Result<JobDetails, String>> {
        self.details
            .as_ref()
            .filter(|(of, _)| *of == id)
            .map(|(_, details)| details)
    }

    pub fn task_details(&self, id: &TaskIdentifier) -> Option<&Result<TaskDetails, String>> {
        self.task_details
            .as_ref()
            .filter(|(of, _)| of == id)
            .map(|(_, details)| details)
    }

    pub fn on_details(&mut self, details: Details) {
        match details {
            Details::Job(id, details) => self.details = Some((id, details)),
            Details::Task(id, details) => self.task_details = Some((id, details)),
        }
    }

    /// Tasks which match the filter, by name
    pub fn visible_tasks(&self) -> Vec<&TaskSummary> {
        let filter = self.filter.to_lowercase();

        self.tasks
            .iter()
            .filter(|task| task.id.to_string().to_lowercase().contains(&filter))
            .collect()
    }

    /// The jobs which run `task`, newest first
    pub fn jobs_of(&self, task: &TaskIdentifier) -> Vec<&Job> {
        self.jobs.iter().filter(|job| job.task == *task).collect()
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

        if let Some(mut tasks) = update.tasks {
            tasks.sort_by_key(|task| task.id.to_string());
            self.tasks = tasks;
        }

        self.sync_task_selection();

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

        if self.show_help {
            // The page below gets no keys
            if matches!(key.code, KeyCode::Char('?' | 'q') | KeyCode::Esc) {
                self.show_help = false;
            }
        } else if key.code == KeyCode::Char('?') && !self.is_typing_filter {
            self.show_help = true;
        } else if self.is_typing_filter {
            self.on_filter_key(key.code);
        } else if matches!(self.view, View::Job { .. }) {
            self.on_job_key(key.code);
        } else if matches!(self.view, View::Task { .. }) {
            self.on_task_key(key.code);
        } else {
            self.on_main_key(key.code);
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
                // The Task panel leads to its page
                KeyCode::Enter if *row == 0 => {
                    let task_page = View::Task {
                        id: job.task.clone(),
                        selected: None,
                        details: DetailsCursor::default(),
                    };
                    self.back.push(std::mem::replace(&mut self.view, task_page));
                }
                KeyCode::Char('y') => {
                    self.clipboard = fields.get(*row).map(|(_, value)| value.clone());
                    details.copied = true;
                }
                KeyCode::Char('q') => self.quit = true,
                KeyCode::Esc => self.view = self.back.pop().unwrap_or(View::Main),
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
            KeyCode::Esc => self.view = self.back.pop().unwrap_or(View::Main),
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

    fn on_task_key(&mut self, key: KeyCode) {
        let View::Task {
            id,
            selected,
            details,
        } = &mut self.view
        else {
            return;
        };

        details.copied = false;

        match (key, details.row) {
            (KeyCode::Char('q'), _) => self.quit = true,
            (KeyCode::Esc, _) => self.view = self.back.pop().unwrap_or(View::Main),
            (KeyCode::Tab, Some(_)) => details.row = None,
            (KeyCode::Tab, None) => details.row = Some(0),
            (KeyCode::Down | KeyCode::Char('j'), Some(row)) => {
                details.row = Some((row + 1).min(task_fields(id).len() - 1));
            }
            (KeyCode::Up | KeyCode::Char('k'), Some(row)) => {
                details.row = Some(row.saturating_sub(1));
            }
            (KeyCode::Char('y'), Some(row)) => {
                self.clipboard = task_fields(id).get(row).map(|(_, value)| value.clone());
                details.copied = true;
            }
            // The rest is for the jobs, while they have the focus
            (_, None) => {
                let jobs: Vec<Ulid> = self
                    .jobs
                    .iter()
                    .filter(|job| job.task == *id)
                    .map(|job| job.id)
                    .collect();
                let current = jobs
                    .iter()
                    .position(|job| Some(*job) == *selected)
                    .unwrap_or(0);
                let next = match key {
                    KeyCode::Down | KeyCode::Char('j') => current.saturating_add(1),
                    KeyCode::Up | KeyCode::Char('k') => current.saturating_sub(1),
                    KeyCode::PageDown => current.saturating_add(PAGE),
                    KeyCode::PageUp => current.saturating_sub(PAGE),
                    KeyCode::Home | KeyCode::Char('g') => 0,
                    KeyCode::End | KeyCode::Char('G') => usize::MAX,
                    KeyCode::Enter => current,
                    _ => return,
                };
                let job = jobs.get(next.min(jobs.len().saturating_sub(1))).copied();
                *selected = job;

                if key == KeyCode::Enter
                    && let Some(id) = job
                {
                    let job_page = View::Job {
                        id,
                        tab: Tab::Logs,
                        scroll: JobScroll::default(),
                        details: DetailsCursor::default(),
                    };
                    self.back.push(std::mem::replace(&mut self.view, job_page));
                }
            }
            _ => {}
        }
    }

    fn on_main_key(&mut self, key: KeyCode) {
        match key {
            KeyCode::Char('q') => self.quit = true,
            // There are only two, so both keys go to the other one
            KeyCode::Char('[' | ']') => {
                self.tab = match self.tab {
                    MainTab::Jobs => MainTab::Tasks,
                    MainTab::Tasks => MainTab::Jobs,
                };
                self.filter.clear();
                self.sync_selection();
                self.sync_task_selection();
            }
            KeyCode::Char('/') => self.is_typing_filter = true,
            KeyCode::Esc => {
                self.filter.clear();
                self.sync_selection();
                self.sync_task_selection();
            }
            _ => match self.tab {
                MainTab::Jobs => self.on_jobs_key(key),
                MainTab::Tasks => self.on_tasks_key(key),
            },
        }
    }

    fn on_tasks_key(&mut self, key: KeyCode) {
        let current = self.task_table.selected().unwrap_or(0);

        match key {
            KeyCode::Down | KeyCode::Char('j') => self.select_task(current.saturating_add(1)),
            KeyCode::Up | KeyCode::Char('k') => self.select_task(current.saturating_sub(1)),
            KeyCode::PageDown => self.select_task(current.saturating_add(PAGE)),
            KeyCode::PageUp => self.select_task(current.saturating_sub(PAGE)),
            KeyCode::Home | KeyCode::Char('g') => self.select_task(0),
            KeyCode::End | KeyCode::Char('G') => self.select_task(usize::MAX),
            KeyCode::Enter => {
                if let Some(id) = self.selected_task.clone() {
                    self.view = View::Task {
                        id,
                        selected: None,
                        details: DetailsCursor::default(),
                    };
                }
            }
            _ => {}
        }
    }

    fn select_task(&mut self, index: usize) {
        let tasks = self.visible_tasks();
        let index = index.min(tasks.len().saturating_sub(1));
        let id = tasks.get(index).map(|task| task.id.clone());

        self.task_table.select(id.as_ref().map(|_| index));
        self.selected_task = id;
    }

    fn sync_task_selection(&mut self) {
        let position = self
            .visible_tasks()
            .iter()
            .position(|task| Some(&task.id) == self.selected_task.as_ref());

        self.select_task(position.or(self.task_table.selected()).unwrap_or(0));
    }

    fn on_jobs_key(&mut self, key: KeyCode) {
        let current = self.table.selected().unwrap_or(0);

        match key {
            KeyCode::Down | KeyCode::Char('j') => self.select(current.saturating_add(1)),
            KeyCode::Up | KeyCode::Char('k') => self.select(current.saturating_sub(1)),
            KeyCode::PageDown => self.select(current.saturating_add(PAGE)),
            KeyCode::PageUp => self.select(current.saturating_sub(PAGE)),
            KeyCode::Home | KeyCode::Char('g') => self.select(0),
            KeyCode::End | KeyCode::Char('G') => self.select(usize::MAX),
            KeyCode::Char('0') => self.set_scope(Scope::All),
            KeyCode::Char('1') => self.set_scope(Scope::Completed),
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

    fn set_scope(&mut self, scope: Scope) {
        self.scope = scope;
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
        self.sync_task_selection();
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
            tasks: None,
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
        assert_eq!(names(&app), ["new", "done", "old"]);

        press(&mut app, &[KeyCode::Char('1')]);
        assert_eq!(names(&app), ["done"]);
        press(&mut app, &[KeyCode::Char('0')]);
        assert_eq!(names(&app), ["new", "done", "old"]);
    }

    #[test]
    fn selection_follows_the_job_across_updates() {
        let old = job(1, "old", JobStatus::Scheduled);
        let mut app = app(vec![old.clone(), job(2, "new", JobStatus::Scheduled)]);
        press(&mut app, &[KeyCode::Char('j')]);
        assert_eq!(selected_name(&app), Some("old"));

        let newest = job(3, "newest", JobStatus::Scheduled);
        app.on_update(Update {
            tasks: None,
            jobs: Ok(vec![old, newest.clone()]),
            pid: None,
        });
        assert_eq!(selected_name(&app), Some("old"));

        app.on_update(Update {
            tasks: None,
            jobs: Ok(vec![newest]),
            pid: None,
        });
        assert_eq!(selected_name(&app), Some("newest"));
        app.on_update(Update {
            tasks: None,
            jobs: Ok(vec![]),
            pid: None,
        });
        assert_eq!(selected_name(&app), None);
        press(&mut app, &[KeyCode::Char('G'), KeyCode::Enter]);
        assert!(matches!(app.view, View::Main));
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

        press(&mut app, &[down, KeyCode::Char('y')]);
        assert_eq!(app.take_clipboard(), Some(Ulid(1).to_string()));

        press(&mut app, &[down, down, KeyCode::Char('y')]);
        assert_eq!(app.take_clipboard().as_deref(), Some("scheduled"));
    }

    fn summary(id: &str) -> TaskSummary {
        TaskSummary {
            id: id.parse().unwrap(),
            uploaded_at: None,
        }
    }

    #[test]
    fn opens_a_job_of_a_task_and_goes_back() {
        let jobs = vec![
            job(1, "old", JobStatus::Scheduled),
            job(2, "new", JobStatus::Scheduled),
        ];
        let mut app = app(jobs.clone());
        app.on_update(Update {
            tasks: Some(vec![summary("wasmq/http@0.1.0")]),
            jobs: Ok(jobs),
            pid: None,
        });

        press(&mut app, &[KeyCode::Char(']'), KeyCode::Enter]);
        press(&mut app, &[KeyCode::Char('j'), KeyCode::Enter]);
        assert_eq!(app.open(), Some(Open::Job(Ulid(1))));

        press(&mut app, &[KeyCode::Esc]);
        assert!(matches!(
            app.view,
            View::Task { selected, .. } if selected == Some(Ulid(1))
        ));
        press(&mut app, &[KeyCode::Esc]);
        assert!(matches!(app.view, View::Main));
    }

    #[test]
    fn opens_the_task_of_a_job_and_goes_back() {
        let mut app = app(vec![job(1, "greet", JobStatus::Scheduled)]);
        press(&mut app, &[KeyCode::Enter, KeyCode::Tab, KeyCode::Enter]);
        let task = "wasmq/http@0.1.0".parse().unwrap();
        assert_eq!(app.open(), Some(Open::Task(task)));

        // Into one of its jobs, then all the way back
        press(&mut app, &[KeyCode::Enter, KeyCode::Esc, KeyCode::Esc]);
        assert!(matches!(
            app.view,
            View::Job { details, .. } if details.row == Some(0)
        ));
        press(&mut app, &[KeyCode::Esc]);
        assert!(matches!(app.view, View::Main));
    }

    #[test]
    fn opens_a_task_from_its_tab() {
        let mut app = app(Vec::new());
        app.on_update(Update {
            tasks: Some(vec![summary("b/two@1.0.0"), summary("a/one@1.0.0")]),
            jobs: Ok(Vec::new()),
            pid: None,
        });

        press(&mut app, &[KeyCode::Char(']'), KeyCode::Char('j')]);
        press(
            &mut app,
            &[KeyCode::Enter, KeyCode::Tab, KeyCode::Char('y')],
        );
        assert_eq!(app.take_clipboard().as_deref(), Some("b/two@1.0.0"));

        press(&mut app, &[KeyCode::Esc]);
        assert!(matches!(app.view, View::Main));
        assert_eq!(app.tab, MainTab::Tasks);
    }

    #[test]
    fn keeps_jobs_when_the_connection_is_lost() {
        let mut app = app(vec![job(1, "greet", JobStatus::Scheduled)]);
        app.on_update(Update {
            tasks: None,
            jobs: Err("refused".into()),
            pid: None,
        });

        assert!(matches!(app.connection, Connection::Disconnected(_)));
        assert_eq!(names(&app), ["greet"]);
    }
}
