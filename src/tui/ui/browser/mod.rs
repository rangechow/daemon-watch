//! Read-only service configuration previews and an optional file list.
//! The frontend session stores only the underlying Detail panel.
mod listing;
mod navigation;
mod view;

use super::{preview, search};
pub(super) use navigation::Browser;
