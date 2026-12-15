//! Render a bounded text preview with line numbers and display-width-aware wrapping.
use super::search::highlight;
use super::wrapping::wrap_ranges;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use std::ops::Range;

/// Display untrusted file names and text literally, including embedded control bytes.
pub(super) fn visible(s: &str) -> String {
    let mut text = String::with_capacity(s.len());
    append_visible(&mut text, s, false);
    text
}

fn append_visible(text: &mut String, s: &str, expand_tabs: bool) {
    for ch in s.chars() {
        if expand_tabs && ch == '\t' {
            text.push_str("    ");
        } else if ch.is_control() {
            text.extend(ch.escape_default());
        } else {
            text.push(ch);
        }
    }
}

pub(super) struct Preview {
    text: String,
    digits: usize,
    width: usize,
    height: u16,
    reveal: bool,
    // Byte ranges avoid allocating a String per row or wrapping the entire file on each redraw.
    rows: Vec<(Option<usize>, Range<usize>)>,
}

impl Preview {
    pub(super) fn new(raw: &str) -> Self {
        let mut text = String::with_capacity(raw.len());
        let mut count = 0usize;
        for line in raw.lines() {
            append_visible(&mut text, line, true);
            text.push('\n');
            count += 1;
        }
        Self {
            text,
            digits: count.to_string().len(),
            width: 0,
            height: 0,
            reveal: false,
            rows: Vec::new(),
        }
    }

    pub(super) fn text(&self) -> &str {
        &self.text
    }

    pub(super) fn reveal_match(&mut self) {
        self.reveal = true;
    }

    fn wrap(&mut self, width: usize) {
        if width == self.width {
            return;
        }
        self.width = width;
        self.rows.clear();
        let mut base = 0;
        for (index, line) in self.text.lines().enumerate() {
            let mut number = Some(index + 1);
            let span = Span::raw(line);
            if span.width() <= width {
                self.rows.push((number, base..base + line.len()));
            } else {
                wrap_ranges(span.styled_graphemes(Style::default()), width, |range| {
                    self.rows.push((number.take(), base + range.start..base + range.end));
                });
            }
            base += line.len() + 1; // newline
        }
    }

    pub(super) fn draw(&mut self, f: &mut Frame, area: Rect, scroll: &mut usize, matches: &[Range<usize>], active: Option<&Range<usize>>) {
        if self.text.is_empty() {
            f.render_widget(Line::from("(empty file)"), area);
            return;
        }
        let numbers = usize::from(area.width) > self.digits + 4;
        let width = area.width as usize - if numbers { self.digits + 2 } else { 0 };
        let resized = self.width != width || self.height != area.height;
        self.height = area.height;
        self.wrap(width);
        // Resolve byte offsets against the current wrap, including after a zoom or resize.
        if (self.reveal || resized)
            && let Some(hit) = active
        {
            let row = self.rows.partition_point(|(_, range)| range.end <= hit.start);
            *scroll = row.saturating_sub(usize::from(area.height) / 2);
        }
        self.reveal = false;
        *scroll = (*scroll).min(self.rows.len().saturating_sub(area.height as usize));
        for (offset, (number, range)) in self.rows.iter().skip(*scroll).take(area.height as usize).enumerate() {
            let mut line = highlight(&self.text[range.clone()], range.start, matches, active, Style::default());
            if numbers {
                let number = number.map(|n| n.to_string()).unwrap_or_default();
                line.insert(0, Span::styled(format!("{number:>width$}  ", width = self.digits), Color::DarkGray));
            }
            f.render_widget(
                Line::from(line),
                Rect {
                    y: area.y + offset as u16,
                    height: 1,
                    ..area
                },
            );
        }
    }
}
