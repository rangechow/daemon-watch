//! Each preview and its temporary picker have independent scroll and search state.
use super::listing::Listing;
use super::preview::{Preview, visible};
use super::search::{Pattern, advance};
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Wrap};
use std::ops::Range;
use std::sync::Arc;

#[derive(Default)]
pub(super) enum Page {
    #[default]
    Loading,
    Error(String),
    NoFiles,
    List(Arc<Listing>),
    File(Preview),
}

#[derive(Default)]
struct Search {
    query: String,
    editing: bool,
    matches: Vec<Range<usize>>,
    current: Option<usize>,
}

impl Search {
    fn active(&self) -> Option<&Range<usize>> {
        self.matches.get(self.current?)
    }
}

#[derive(Default)]
pub(super) struct View {
    pub(super) index: usize,
    pub(super) root: String,
    pub(super) path: String,
    pub(super) page: Page,
    pub(super) truncated: bool,
    pub(super) cursor: usize,
    pub(super) reselect: Option<String>,
    height: usize,
    search: Search,
}

impl View {
    pub(super) fn new(index: usize) -> Self {
        Self { index, ..Default::default() }
    }

    pub(super) fn show_list(&mut self, listing: Arc<Listing>, cursor: usize) {
        self.cursor = cursor;
        self.truncated = listing.truncated;
        self.path = listing.path.clone().unwrap_or_default();
        self.page = Page::List(listing);
    }

    pub(super) fn clear_search(&mut self) {
        self.search = Search::default();
    }

    pub(super) fn search_input(&self) -> Option<&str> {
        self.search.editing.then_some(&self.search.query)
    }

    pub(super) fn has_search(&self) -> bool {
        self.search.editing || !self.search.query.is_empty()
    }

    pub(super) fn edit_search(&mut self, key: KeyCode) {
        match key {
            KeyCode::Esc => self.clear_search(),
            KeyCode::Enter => self.search.editing = false,
            KeyCode::Backspace => {
                self.search.query.pop();
                self.find();
            }
            KeyCode::Char(c) if !c.is_control() => {
                self.search.query.push(c);
                self.find();
            }
            _ => {}
        }
    }

    pub(super) fn navigate(&mut self, key: KeyCode) {
        let step = self.height.saturating_sub(1).max(1);
        match key {
            KeyCode::Char('/') => {
                self.clear_search();
                self.search.editing = true;
            }
            KeyCode::Char('n' | 'N') => self.next_match(key == KeyCode::Char('N')),
            KeyCode::Up | KeyCode::Char('k') => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => self.cursor = self.cursor.saturating_add(1),
            KeyCode::PageUp => self.cursor = self.cursor.saturating_sub(step),
            KeyCode::PageDown => self.cursor = self.cursor.saturating_add(step),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = usize::MAX,
            _ => {}
        }
    }

    pub(super) fn find(&mut self) {
        let text = match &self.page {
            Page::List(list) => list.text.as_str(),
            Page::File(file) => file.text(),
            _ => "",
        };
        self.search.matches = Pattern::new(&self.search.query).map_or_else(Vec::new, |pattern| pattern.ranges(text));
        self.search.current = None;
        self.next_match(false);
    }

    fn next_match(&mut self, backwards: bool) {
        let search = &mut self.search;
        search.current = advance(search.current, search.matches.len(), backwards);
        let Some(active) = search.active() else { return };
        match &mut self.page {
            Page::List(list) => self.cursor = list.index_at(active.start),
            Page::File(file) => file.reveal_match(),
            _ => {}
        }
    }

    pub(super) fn prefix(&self) -> String {
        let warning = if self.truncated { "[truncated] " } else { "" };
        let search = match self.search.current {
            Some(i) => format!("[{}/{}] /{} ", i + 1, self.search.matches.len(), self.search.query),
            None if !self.search.query.is_empty() && !matches!(self.page, Page::Loading) => format!("[no matches] /{} ", self.search.query),
            None => String::new(),
        };
        format!("{search}{warning}")
    }

    pub(super) fn draw(&mut self, f: &mut Frame, mut area: Rect) {
        if area.is_empty() {
            return;
        }
        if area.height > 1 && !self.root.is_empty() {
            let mut full = std::path::PathBuf::from(&self.root);
            if !self.path.is_empty() {
                full.push(&self.path);
            }
            let line = Line::styled(visible(&full.to_string_lossy()), Color::LightCyan);
            let line = if line.width() > area.width as usize { line.right_aligned() } else { line };
            f.render_widget(line, Rect { height: 1, ..area });
            area.y += 1;
            area.height -= 1;
        }
        self.height = area.height as usize;
        match &mut self.page {
            Page::NoFiles => f.render_widget(Line::from("No files here. Press l to browse."), area),
            Page::Loading => f.render_widget(Line::from("loading…"), area),
            Page::Error(message) => f.render_widget(Paragraph::new(message.as_str()).style(Color::Yellow).wrap(Wrap { trim: false }), area),
            Page::List(list) => list.draw(f, area, &mut self.cursor, &self.search.matches, self.search.active()),
            Page::File(file) => file.draw(f, area, &mut self.cursor, &self.search.matches, self.search.active()),
        }
    }
}
