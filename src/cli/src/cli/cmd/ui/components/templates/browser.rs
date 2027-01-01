use ratatui::layout::{Constraint, Layout, Rect};

use crate::cli::cmd::ui::components::molecules::FilterPrompt;
use crate::cli::cmd::ui::components::organisms::Header;

/// Areas of the screen, shared by every page
pub struct Browser {
    pub header: Rect,
    /// Empty unless the page has a prompt
    pub prompt: Rect,
    pub body: Rect,
    /// Breadcrumbs and key hints
    pub footer: Rect,
}

impl Browser {
    pub fn new(area: Rect, has_prompt: bool) -> Self {
        let prompt_height = if has_prompt { FilterPrompt::HEIGHT } else { 0 };
        let [header, prompt, body, footer] = Layout::vertical([
            Constraint::Length(Header::HEIGHT),
            Constraint::Length(prompt_height),
            Constraint::Min(3),
            Constraint::Length(1),
        ])
        .areas(area);

        Self {
            header,
            prompt,
            body,
            footer,
        }
    }
}
