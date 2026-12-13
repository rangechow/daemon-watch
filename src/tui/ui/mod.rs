//! Frontend display state, keyboard workflows, asynchronous runtime and rendering.
mod about;
mod browser;
mod detail;
mod input;
mod logs;
mod menu;
mod panel;
mod popup;
mod preview;
mod render;
mod run;
mod scatter;
mod services;
mod state;
#[cfg(test)]
mod tests;
mod wrapping;

use crate::tui::background::Cmd;
pub use run::{run, run_with_session};
use state::{Focus, Panel, Ui};
