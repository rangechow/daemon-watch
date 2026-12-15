//! One bounded directory snapshot, or the service's declared config source names.
use super::preview::visible;
use super::search::highlight;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use serde::Deserialize;
use std::ops::Range;

#[derive(Deserialize)]
pub(super) struct Entry {
    pub(super) name: String,
    pub(super) directory: bool,
    #[serde(skip)]
    label: Range<usize>,
}

pub(super) struct Listing {
    // None identifies the source picker. An empty string is a source's root directory.
    pub(super) path: Option<String>,
    pub(super) entries: Vec<Entry>,
    pub(super) text: String,
    pub(super) truncated: bool,
}

impl Listing {
    pub(super) fn sources(ids: &[String]) -> Self {
        let entries = ids
            .iter()
            .map(|name| Entry {
                name: name.clone(),
                directory: false,
                label: 0..0,
            })
            .collect();
        Self::new(None, entries, false)
    }

    pub(super) fn new(path: Option<String>, mut entries: Vec<Entry>, truncated: bool) -> Self {
        let mut text = String::new();
        for entry in &mut entries {
            let start = text.len();
            text.push_str(&visible(&entry.name));
            entry.label = start..text.len();
            text.push('\n');
        }
        Self {
            path,
            entries,
            text,
            truncated,
        }
    }

    pub(super) fn index_at(&self, hit: usize) -> usize {
        self.entries.partition_point(|e| e.label.end <= hit)
    }

    pub(super) fn index_of(&self, name: &str) -> usize {
        self.entries.iter().position(|e| e.name == name).unwrap_or(0)
    }

    pub(super) fn child(&self, name: &str) -> String {
        match self.path.as_deref() {
            Some(parent) if !parent.is_empty() => format!("{parent}/{name}"),
            _ => name.to_owned(),
        }
    }

    pub(super) fn next_file(&self, current: &str) -> Option<String> {
        let index = self.entries.iter().position(|e| !e.directory && e.name == current)?;
        self.entries[index + 1..]
            .iter()
            .chain(&self.entries[..index])
            .find(|e| !e.directory)
            .map(|e| self.child(&e.name))
    }

    pub(super) fn draw(&self, f: &mut Frame, area: Rect, cursor: &mut usize, matches: &[Range<usize>], active: Option<&Range<usize>>) {
        if self.entries.is_empty() {
            f.render_widget(Line::from("(empty directory)"), area);
            return;
        }
        let height = area.height as usize;
        *cursor = (*cursor).min(self.entries.len() - 1);
        let start = cursor.saturating_sub(height / 2).min(self.entries.len().saturating_sub(height));
        for (offset, entry) in self.entries.iter().skip(start).take(height).enumerate() {
            let selected = start + offset == *cursor;
            let suffix = if entry.directory { "/" } else { "" };
            let style = if selected {
                Style::default().fg(Color::Black).bg(Color::LightCyan).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(if entry.directory { Color::LightCyan } else { Color::Reset })
            };
            let mut left = entry.label.start;
            if let Some(hit) = active
                && entry.label.contains(&hit.start)
                && Span::raw(&self.text[left..hit.end]).width() + 2 > usize::from(area.width)
            {
                for g in Span::raw(&self.text[entry.label.clone()]).styled_graphemes(style) {
                    if left + g.symbol.len() > hit.start {
                        break;
                    }
                    left += g.symbol.len();
                }
            }
            let pointer = if selected { "▶" } else { " " };
            let clipped = if left > entry.label.start { "…" } else { " " };
            let mut name = vec![Span::styled(pointer, style), Span::styled(clipped, style)];
            name.extend(highlight(&self.text[left..entry.label.end], left, matches, active, style));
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
}
