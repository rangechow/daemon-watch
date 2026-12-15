//! Temporary, read-only lower pane. Only the underlying log/detail view is saved in a session.
use super::preview::{Preview, visible};
use super::search::{Pattern, advance, highlight};
use super::{Cmd, Ui};
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use serde::Deserialize;
use serde_json::Value;
use std::ops::Range;
use tokio::sync::mpsc::Sender;

#[derive(Deserialize)]
struct Entry {
    name: String,
    directory: bool,
    #[serde(skip)]
    label: Range<usize>,
}

enum Page {
    Loading,
    Error(String),
    Directory { entries: Vec<Entry>, text: String },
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

pub(super) struct Browser {
    service: String,
    sources: Vec<String>,
    index: usize,
    root: String,
    path: String,
    page: Page,
    truncated: bool,
    cursor: usize,
    page_size: usize,
    reselect: Option<String>,
    search: Search,
}

impl Ui {
    pub(super) fn config_sources(&self) -> impl Iterator<Item = &str> {
        self.selected_svc()
            .filter(|_| self.stale.is_none())
            .and_then(|s| s["config_sources"].as_array())
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
    }

    pub(super) fn open_browser(&mut self, cmd: &Sender<Cmd>) {
        let sources: Vec<_> = self.config_sources().map(str::to_owned).collect();
        if sources.is_empty() {
            return;
        }
        self.browser = Some(Browser {
            service: self.selected.clone().unwrap_or_default(),
            sources,
            index: 0,
            root: String::new(),
            path: String::new(),
            page: Page::Loading,
            truncated: false,
            cursor: 0,
            page_size: 1,
            reselect: None,
            search: Search::default(),
        });
        self.request_config(cmd);
    }

    fn request_config(&mut self, cmd: &Sender<Cmd>) {
        let Some(b) = &mut self.browser else { return };
        self.browse_generation += 1;
        b.truncated = false;
        b.page = Page::Loading;
        b.search = Search::default();
        if cmd
            .try_send(Cmd::Browse {
                generation: self.browse_generation,
                service: b.service.clone(),
                source: b.sources[b.index].clone(),
                revision: self.snap["config_revision"].as_str().unwrap_or_default().into(),
                path: b.path.clone(),
            })
            .is_err()
        {
            b.page = Page::Error("command queue unavailable; press R to retry".into());
        }
    }

    pub(super) fn browser_key(&mut self, key: KeyCode, cmd: &Sender<Cmd>) {
        let Some(b) = &mut self.browser else { return };
        if b.search.editing {
            match key {
                KeyCode::Esc => b.search = Search::default(),
                KeyCode::Enter => b.search.editing = false,
                KeyCode::Backspace => {
                    b.search.query.pop();
                    b.find();
                }
                KeyCode::Char(c) if !c.is_control() => {
                    b.search.query.push(c);
                    b.find();
                }
                _ => {}
            }
            return;
        }
        let step = b.page_size.saturating_sub(1).max(1);
        match key {
            KeyCode::Char('/') => {
                b.search = Search {
                    editing: true,
                    ..Default::default()
                }
            }
            KeyCode::Char('n' | 'N') => b.next_match(key == KeyCode::Char('N')),
            KeyCode::Esc if b.has_search() => b.search = Search::default(),
            KeyCode::Esc => self.browser = None,
            KeyCode::Up | KeyCode::Char('k') => b.cursor = b.cursor.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => b.cursor = b.cursor.saturating_add(1),
            KeyCode::PageUp => b.cursor = b.cursor.saturating_sub(step),
            KeyCode::PageDown => b.cursor = b.cursor.saturating_add(step),
            KeyCode::Home => b.cursor = 0,
            KeyCode::End => b.cursor = usize::MAX,
            KeyCode::Tab => {
                b.index = (b.index + 1) % b.sources.len();
                b.root.clear();
                b.path.clear();
                b.reselect = None;
                b.cursor = 0;
                self.request_config(cmd);
            }
            KeyCode::Char('R') => {
                if let Page::Directory { entries, .. } = &b.page {
                    b.reselect = entries.get(b.cursor).map(|e| e.name.clone());
                }
                self.request_config(cmd);
            }
            KeyCode::Enter => {
                let Page::Directory { entries, .. } = &b.page else { return };
                let Some(entry) = entries.get(b.cursor) else { return };
                if !b.path.is_empty() {
                    b.path.push('/');
                }
                b.path.push_str(&entry.name);
                b.cursor = 0;
                self.request_config(cmd);
            }
            KeyCode::Backspace if !b.path.is_empty() => {
                let (parent, name) = b.path.rsplit_once('/').unwrap_or(("", &b.path));
                b.reselect = Some(name.into());
                b.path.truncate(parent.len());
                b.cursor = 0;
                self.request_config(cmd);
            }
            _ => {}
        }
    }
}

impl Browser {
    pub(super) fn can_open(&self) -> bool {
        matches!(&self.page, Page::Directory { entries, .. } if !entries.is_empty())
    }

    pub(super) fn search_input(&self) -> Option<&str> {
        self.search.editing.then_some(&self.search.query)
    }

    pub(super) fn has_search(&self) -> bool {
        self.search.editing || !self.search.query.is_empty()
    }

    fn find(&mut self) {
        let text = match &self.page {
            Page::Directory { text, .. } => text.as_str(),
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
            Page::Directory { entries, .. } => self.cursor = entries.partition_point(|e| e.label.end <= active.start),
            Page::File(file) => file.reveal_match(),
            _ => {}
        }
    }

    pub(super) fn apply(&mut self, result: Result<Value, String>) {
        let mut item = match result {
            Ok(item) => item,
            Err(message) => {
                self.page = Page::Error(visible(&message));
                return;
            }
        };
        self.root = item["root"].as_str().unwrap_or_default().to_owned();
        self.truncated = item["truncated"] == true;
        let reselect = self.reselect.take();
        self.page = match item["kind"].as_str() {
            Some("directory") => match serde_json::from_value::<Vec<Entry>>(item["entries"].take()) {
                Ok(mut entries) => {
                    if let Some(name) = reselect {
                        self.cursor = entries.iter().position(|e| e.name == name).unwrap_or(0);
                    }
                    // Search the escaped names, leaving raw names intact for navigation.
                    let mut text = String::new();
                    for entry in &mut entries {
                        let start = text.len();
                        text.push_str(&visible(&entry.name));
                        entry.label = start..text.len();
                        text.push('\n');
                    }
                    Page::Directory { entries, text }
                }
                Err(_) => Page::Error("invalid config directory response".into()),
            },
            Some("file") if item["text"].is_string() => Page::File(Preview::new(item["text"].as_str().unwrap())),
            _ => Page::Error("invalid config response".into()),
        };
        if self.has_search() {
            self.find(); // Input can arrive while the requested page is still loading.
        }
    }

    pub(super) fn title(&self) -> String {
        let source = &self.sources[self.index];
        let position = if self.sources.len() > 1 {
            format!(" {}/{}", self.index + 1, self.sources.len())
        } else {
            String::new()
        };
        let warning = if self.truncated { "[truncated] " } else { "" };
        let search = match self.search.current {
            Some(i) => format!("[{}/{}] /{} ", i + 1, self.search.matches.len(), self.search.query),
            None if !self.search.query.is_empty() && !matches!(self.page, Page::Loading) => format!("[no matches] /{} ", self.search.query),
            None => String::new(),
        };
        format!(" {search}{warning}config: {}:{source}{position} ", self.service)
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
        self.page_size = area.height as usize;
        match &mut self.page {
            Page::Loading => f.render_widget(Line::from("loading…"), area),
            Page::Error(message) => f.render_widget(Paragraph::new(message.as_str()).style(Color::Yellow).wrap(Wrap { trim: false }), area),
            Page::Directory { entries, .. } if entries.is_empty() => f.render_widget(Line::from("(empty directory)"), area),
            Page::Directory { entries, text } => {
                self.cursor = self.cursor.min(entries.len() - 1);
                let start = self.cursor.saturating_sub(self.page_size / 2).min(entries.len().saturating_sub(self.page_size));
                for (offset, entry) in entries.iter().skip(start).take(self.page_size).enumerate() {
                    let selected = start + offset == self.cursor;
                    let suffix = if entry.directory { "/" } else { "" };
                    let style = if selected {
                        Style::default().fg(Color::Black).bg(Color::LightCyan).add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(if entry.directory { Color::LightCyan } else { Color::Reset })
                    };
                    let active = self.search.active();
                    let mut left = entry.label.start;
                    if let Some(hit) = active
                        && entry.label.contains(&hit.start)
                        && Span::raw(&text[left..hit.end]).width() + 2 > usize::from(area.width)
                    {
                        // Reveal the hit without slicing through a grapheme in a long name.
                        for g in Span::raw(&text[entry.label.clone()]).styled_graphemes(style) {
                            if left + g.symbol.len() > hit.start {
                                break;
                            }
                            left += g.symbol.len();
                        }
                    }
                    let pointer = if selected { "▶" } else { " " };
                    let clipped = if left > entry.label.start { "…" } else { " " };
                    let mut name = vec![Span::styled(pointer, style), Span::styled(clipped, style)];
                    name.extend(highlight(&text[left..entry.label.end], left, &self.search.matches, active, style));
                    name.push(Span::styled(suffix, style));
                    f.render_widget(
                        Line::from(name),
                        Rect {
                            y: area.y + offset as u16,
                            height: 1,
                            ..area
                        },
                    );
                }
            }
            Page::File(file) => file.draw(f, area, &mut self.cursor, &self.search.matches, self.search.active()),
        }
    }
}
