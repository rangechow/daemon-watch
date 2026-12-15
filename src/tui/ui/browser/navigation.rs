//! Switch services, files and sources without exposing an intermediate directory page.
use super::super::{Cmd, Ui};
use super::listing::Listing;
use super::preview;
use super::view::{Page, View};
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::Rect;
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::mpsc::Sender;

pub(in crate::tui::ui) struct Browser {
    service: String,
    sources: Vec<String>,
    view: View,
    // The current preview's directory also supplies the Tab order. Navigating
    // the picker must not change that order until a new file is chosen.
    folder: Option<Arc<Listing>>,
    saved_preview: Option<View>,
    // Until the root reply arrives we don't know whether to list files or source IDs.
    list_pending: bool,
}

impl Ui {
    pub(in crate::tui::ui) fn config_sources(&self) -> impl Iterator<Item = &str> {
        self.selected_svc()
            .filter(|_| self.stale.is_none())
            .and_then(|s| s["config_sources"].as_array())
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
    }

    pub(in crate::tui::ui) fn open_browser(&mut self, cmd: &Sender<Cmd>) {
        let sources: Vec<_> = self.config_sources().map(str::to_owned).collect();
        self.browser = None;
        if sources.is_empty() {
            return;
        }
        self.browser = Some(Browser {
            service: self.selected.clone().unwrap_or_default(),
            sources,
            view: View::default(),
            folder: None,
            saved_preview: None,
            list_pending: false,
        });
        self.request_config(cmd);
    }

    fn request_config(&mut self, cmd: &Sender<Cmd>) {
        let Some(b) = &mut self.browser else { return };
        self.browse_generation += 1;
        let v = &mut b.view;
        v.truncated = false;
        v.page = Page::Loading;
        if cmd
            .try_send(Cmd::Browse {
                generation: self.browse_generation,
                service: b.service.clone(),
                source: b.sources[v.index].clone(),
                revision: self.snap["config_revision"].as_str().unwrap_or_default().into(),
                path: v.path.clone(),
            })
            .is_err()
        {
            v.page = Page::Error("Command queue unavailable. Press R to retry.".into());
        }
    }

    pub(in crate::tui::ui) fn apply_config_file(&mut self, generation: u64, result: Result<Value, String>, cmd: &Sender<Cmd>) {
        if generation != self.browse_generation {
            return;
        }
        let Some(browser) = &mut self.browser else { return };
        let show_list = std::mem::take(&mut browser.list_pending);
        let read_first = browser.apply(result);
        if show_list {
            browser.show_list();
        } else if read_first {
            self.request_config(cmd);
        }
    }

    pub(in crate::tui::ui) fn browser_key(&mut self, key: KeyCode, cmd: &Sender<Cmd>) {
        let Some(b) = &mut self.browser else { return };
        if b.search_input().is_some() {
            b.view.edit_search(key);
            return;
        }
        match key {
            KeyCode::Esc | KeyCode::Char('l') if b.list_pending => b.list_pending = false,
            _ if b.list_pending => {}
            KeyCode::Esc if b.has_search() => b.view.clear_search(),
            KeyCode::Esc | KeyCode::Char('l') if b.in_list() => {
                // A directory response already on its way must not replace the restored file.
                self.browse_generation += 1;
                b.view = b.saved_preview.take().unwrap();
                if matches!(b.view.page, Page::Loading) {
                    self.request_config(cmd);
                }
            }
            KeyCode::Esc => self.browser = None,
            KeyCode::Char('l') if b.folder.is_none() && matches!(b.view.page, Page::Loading) => b.list_pending = true,
            KeyCode::Char('l') => {
                self.browse_generation += 1;
                b.show_list();
            }
            KeyCode::Tab if b.advance_config() => self.request_config(cmd),
            KeyCode::Enter if b.choose() => self.request_config(cmd),
            KeyCode::Backspace if b.in_list() && !b.view.path.is_empty() => {
                let (parent, name) = b.view.path.rsplit_once('/').unwrap_or(("", &b.view.path));
                b.view.reselect = Some(name.into());
                b.view.path.truncate(parent.len());
                b.view.clear_search();
                self.request_config(cmd);
            }
            KeyCode::Char('R') => {
                if let Page::List(list) = &b.view.page {
                    if list.path.is_none() {
                        return;
                    }
                    b.view.reselect = list.entries.get(b.view.cursor).map(|e| e.name.clone());
                }
                b.view.clear_search();
                self.request_config(cmd);
            }
            _ => b.view.navigate(key),
        }
    }
}

impl Browser {
    pub(in crate::tui::ui) fn in_list(&self) -> bool {
        self.saved_preview.is_some() || self.list_pending
    }

    pub(in crate::tui::ui) fn has_search(&self) -> bool {
        !self.list_pending && self.view.has_search()
    }

    pub(in crate::tui::ui) fn search_input(&self) -> Option<&str> {
        self.view.search_input()
    }

    pub(in crate::tui::ui) fn cycles_files(&self) -> bool {
        !self.in_list()
            && self
                .folder
                .as_ref()
                .is_some_and(|dir| dir.entries.iter().filter(|e| !e.directory).nth(1).is_some())
    }

    fn show_list(&mut self) {
        let mut picker = View::new(self.view.index);
        if let Some(dir) = &self.folder {
            picker.root.clone_from(&self.view.root);
            let name = self.view.path.rsplit('/').next().unwrap_or_default();
            picker.show_list(dir.clone(), dir.index_of(name));
        } else {
            picker.show_list(Arc::new(Listing::sources(&self.sources)), self.view.index);
        }
        self.saved_preview = Some(std::mem::replace(&mut self.view, picker));
    }

    fn advance_config(&mut self) -> bool {
        if !self.in_list()
            && let Some(dir) = &self.folder
            && let Some(path) = dir.next_file(self.view.path.rsplit('/').next().unwrap_or_default())
        {
            self.view.path = path;
            self.view.cursor = 0;
            self.view.clear_search();
            return true;
        }
        if self.sources.len() < 2 {
            return false;
        }
        if !self.in_list() {
            self.folder = None;
        }
        self.view = View::new((self.view.index + 1) % self.sources.len());
        true
    }

    fn choose(&mut self) -> bool {
        let Page::List(list) = &self.view.page else { return false };
        let Some(entry) = list.entries.get(self.view.cursor) else { return false };
        if list.path.is_none() {
            self.view = View::new(self.view.cursor);
            self.folder = None;
            self.saved_preview = None;
        } else {
            self.view.path = list.child(&entry.name);
            if !entry.directory {
                self.folder = Some(list.clone());
                self.saved_preview = None;
            }
            self.view.cursor = 0;
            self.view.clear_search();
        }
        true
    }

    /// A directory reply in preview mode schedules one file read. Never walk
    /// subdirectories automatically, and never paint a list without explicit input.
    fn apply(&mut self, result: Result<Value, String>) -> bool {
        let mut item = match result {
            Ok(item) => item,
            Err(message) => {
                self.view.page = Page::Error(preview::visible(&message));
                return false;
            }
        };
        let picking = self.in_list();
        let v = &mut self.view;
        v.root = item["root"].as_str().unwrap_or_default().to_owned();
        v.truncated = item["truncated"] == true;
        v.page = match item["kind"].as_str() {
            Some("directory") => {
                let Ok(entries) = serde_json::from_value(item["entries"].take()) else {
                    v.page = Page::Error("invalid config directory response".into());
                    return false;
                };
                let dir = Arc::new(Listing::new(Some(v.path.clone()), entries, v.truncated));
                if picking {
                    v.cursor = v.reselect.take().map_or(0, |name| dir.index_of(&name));
                    Page::List(dir)
                } else {
                    self.folder = Some(dir.clone());
                    if let Some(file) = dir.entries.iter().find(|e| !e.directory) {
                        v.path = dir.child(&file.name);
                        v.cursor = 0;
                        return true;
                    }
                    Page::NoFiles
                }
            }
            Some("file") if item["text"].is_string() => {
                if picking {
                    self.saved_preview = None;
                    self.folder = None;
                }
                Page::File(preview::Preview::new(item["text"].as_str().unwrap()))
            }
            _ => Page::Error("invalid config response".into()),
        };
        if v.has_search() {
            v.find();
        }
        false
    }

    pub(in crate::tui::ui) fn title(&self) -> String {
        let index = self.view.index;
        let source = &self.sources[index];
        let position = if self.sources.len() > 1 {
            format!(" {}/{}", index + 1, self.sources.len())
        } else {
            String::new()
        };
        let mode = if self.in_list() { "config list" } else { "config" };
        format!(" {}{mode}: {}:{source}{position} ", self.view.prefix(), self.service)
    }

    pub(in crate::tui::ui) fn draw(&mut self, f: &mut Frame, area: Rect) {
        self.view.draw(f, area);
    }
}
