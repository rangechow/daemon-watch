//! Keep one count per retained record. Resolve byte ranges only for the visible page.
use super::Ui;
use super::search::{Pattern, advance};
use ratatui::text::Line;
use std::collections::VecDeque;
use std::ops::Range;

#[derive(Default)]
pub(super) struct LogSearch {
    query: String,
    pattern: Option<Pattern>,
    counts: VecDeque<usize>,
    total: usize,
    // A deliberate jump pins the occurrence while more records arrive.
    selected: Option<usize>,
    pub(super) reveal: bool,
    size: (u16, u16),
}

impl LogSearch {
    pub(super) fn sync(&mut self, query: &str, lines: &VecDeque<Line<'_>>) {
        if self.query != query {
            *self = Self {
                query: query.to_owned(),
                pattern: Pattern::new(query),
                ..Self::default()
            };
        }
        let Some(pattern) = &self.pattern else { return };
        for line in lines.iter().skip(self.counts.len()) {
            let count = pattern.count(&line.to_string());
            self.counts.push_back(count);
            self.total += count;
        }
    }

    pub(super) fn evict(&mut self) {
        if let Some(count) = self.counts.pop_front() {
            self.total -= count;
            self.selected = self.selected.and_then(|i| i.checked_sub(count));
        }
    }

    // In follow mode the last occurrence is current. When paused, additions
    // beyond the bottom record do not change the current occurrence.
    fn current(&self, cutoff: usize) -> Option<usize> {
        self.selected.or_else(|| {
            if cutoff >= self.counts.len() {
                self.total.checked_sub(1)
            } else {
                self.counts.iter().take(cutoff).sum::<usize>().checked_sub(1)
            }
        })
    }

    pub(super) fn label(&self, cutoff: usize) -> String {
        if self.query.is_empty() {
            return String::new();
        }
        let count = match self.current(cutoff) {
            Some(i) => format!("{}/{}", i + 1, self.total),
            None if self.total == 0 => "no matches".into(),
            None => format!("{} matches", self.total),
        };
        format!(" [{count}] /{}", self.query)
    }

    /// Return the record index and ordinal within that record.
    pub(super) fn location(&self, cutoff: usize) -> Option<(usize, usize)> {
        let mut ordinal = self.current(cutoff)?;
        for (index, count) in self.counts.iter().copied().enumerate() {
            if ordinal < count {
                return Some((index, ordinal));
            }
            ordinal -= count;
        }
        None
    }

    pub(super) fn ranges(&self, index: usize, line: &Line<'_>) -> Vec<Range<usize>> {
        if self.counts.get(index).copied().unwrap_or_default() == 0 {
            return Vec::new();
        }
        self.pattern.as_ref().map(|p| p.ranges(&line.to_string())).unwrap_or_default()
    }

    pub(super) fn pinned(&self) -> bool {
        self.selected.is_some()
    }

    pub(super) fn should_reveal(&mut self, width: u16, height: u16) -> bool {
        let resized = self.size != (width, height);
        self.size = (width, height);
        (std::mem::take(&mut self.reveal) || resized) && self.pinned()
    }

    pub(super) fn manual_scroll(&mut self) {
        self.reveal = false;
    }

    pub(super) fn follow(&mut self) {
        self.selected = None;
        self.manual_scroll();
    }
}

impl Ui {
    pub(super) fn step_log_match(&mut self, backwards: bool) {
        if self.log_query.is_empty() {
            self.notice("Press / to search the current log".into());
            return;
        }
        let search = &mut self.log_search;
        search.sync(&self.log_query, &self.log_lines);
        let cutoff = self.log_lines.len().saturating_sub(self.log_scroll);
        if let Some(next) = advance(search.current(cutoff), search.total, backwards) {
            search.selected = Some(next);
            search.reveal = true;
            self.log_paused = true;
        }
    }
}
