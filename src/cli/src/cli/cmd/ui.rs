mod app;
mod components;
mod pages;
#[cfg(test)]
mod secrets_tests;

use std::io::{IsTerminal, stdin, stdout};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::Parser;
use crossterm::clipboard::CopyToClipboard;
use crossterm::execute;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event};
use tokio::sync::mpsc::{Receiver, Sender, channel};
use tokio::sync::watch;
use tokio::time::{MissedTickBehavior, interval, timeout};

use wasmq::client::Client;

use self::app::{App, Details, Open, Update};
use crate::process::pid_file::running_pid;
use crate::utils::{shutdown_signal, wasmq_home};

const URL: &str = "http://localhost:9276";
const POLL_INTERVAL: Duration = Duration::from_secs(2);
const DETAILS_INTERVAL: Duration = Duration::from_secs(1);
const POLL_TIMEOUT: Duration = Duration::from_secs(5);
const REDRAW_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Debug, Parser)]
pub struct UiOpt {}

impl UiOpt {
    pub async fn exec(&self) -> Result<()> {
        if !stdin().is_terminal() || !stdout().is_terminal() {
            bail!("`wasmq ui` needs an interactive terminal");
        }

        let terminal = ratatui::try_init().context("Failed to set up the terminal")?;
        let result = run(terminal).await;
        ratatui::restore();

        result
    }
}

async fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let mut app = App::new(URL);
    let mut events = read_events();
    let mut updates = poll_updates();
    let (open_page, opened) = watch::channel(None);
    let mut details = poll_details(opened);
    // Keeps relative times current between updates
    let mut redraw = interval(REDRAW_INTERVAL);
    let shutdown = shutdown_signal();
    tokio::pin!(shutdown);

    while !app.should_quit() {
        open_page.send_if_modified(|open| {
            let changed = *open != app.open();
            *open = app.open();
            changed
        });
        terminal.draw(|frame| pages::draw(frame, &mut app))?;

        tokio::select! {
            event = events.recv() => match event.context("Terminal input closed")?? {
                Event::Key(key) if key.is_press() => {
                    app.on_key(key);

                    // Through the terminal (OSC 52), which also works over SSH
                    if let Some(text) = app.take_clipboard() {
                        execute!(stdout(), CopyToClipboard::to_clipboard_from(text))
                            .context("Failed to copy to the clipboard")?;
                    }
                }
                _ => {}
            },
            Some(update) = updates.recv() => app.on_update(update),
            Some(details) = details.recv() => app.on_details(details),
            _ = redraw.tick() => {}
            _ = &mut shutdown => break,
        }
    }

    Ok(())
}

/// Reads on a plain thread because Tokio waits for blocking reads on shutdown
fn read_events() -> Receiver<std::io::Result<Event>> {
    let (tx, rx) = channel(16);

    thread::spawn(move || {
        loop {
            let event = event::read();
            let failed = event.is_err();

            if tx.blocking_send(event).is_err() || failed {
                break;
            }
        }
    });

    rx
}

/// Polls the running instance. Keeps trying, so the UI connects once there is one.
fn poll_updates() -> Receiver<Update> {
    let (tx, rx) = channel(1);
    tokio::spawn(poll(tx));
    rx
}

/// Polls what's known about the open page, starting as soon as one is opened
fn poll_details(mut opened: watch::Receiver<Option<Open>>) -> Receiver<Details> {
    let (tx, rx) = channel(1);

    tokio::spawn(async move {
        let client = Client::new(URL);
        let mut interval = interval(DETAILS_INTERVAL);
        interval.set_missed_tick_behavior(MissedTickBehavior::Delay);

        loop {
            tokio::select! {
                _ = interval.tick() => {}
                changed = opened.changed() => if changed.is_err() {
                    break;
                },
            }

            let Some(open) = opened.borrow_and_update().clone() else {
                continue;
            };
            let details = match open {
                Open::Job(id) => Details::Job(id, request(client.api.v0.jobs.details(id)).await),
                Open::Task(id) => {
                    let details = request(client.api.v0.tasks.details(&id)).await;
                    Details::Task(id, details)
                }
            };

            if tx.send(details).await.is_err() {
                break;
            }
        }
    });

    rx
}

async fn request<T>(response: impl Future<Output = Result<T>>) -> Result<T, String> {
    match timeout(POLL_TIMEOUT, response).await {
        Ok(result) => result.map_err(|err| format!("{err:#}")),
        Err(_) => Err(format!("No response after {POLL_TIMEOUT:?}")),
    }
}

async fn poll(tx: Sender<Update>) {
    let client = Client::new(URL);
    let mut interval = interval(POLL_INTERVAL);
    interval.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        interval.tick().await;

        let jobs = request(client.api.v0.jobs.retrieve()).await;
        let tasks = request(client.api.v0.tasks.retrieve()).await.ok();
        // There is no PID when the instance runs elsewhere, such as in Docker
        let pid = wasmq_home()
            .and_then(|home| running_pid(&home))
            .ok()
            .flatten();

        if tx.send(Update { jobs, tasks, pid }).await.is_err() {
            break;
        }
    }
}
