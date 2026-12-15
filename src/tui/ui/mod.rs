//! Frontend display state, keyboard workflows, asynchronous runtime and rendering.
mod about;
mod browser;
mod detail;
mod groups;
mod header;
mod input;
mod log_search;
mod logs;
mod menu;
mod panel;
mod popup;
mod preview;
mod render;
mod run;
mod scatter;
mod search;
mod services;
mod shortcuts;
mod state;
#[cfg(test)]
mod tests;
mod wrapping;

use crate::tui::background::Cmd;
pub use run::{run, run_with_session};
use state::{Focus, Panel, Ui};
