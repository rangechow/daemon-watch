//! Keep the bottom of the log view anchored to a record and a row within that record.
use super::Ui;
use super::wrapping::wrap_ranges;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use std::ops::Range;

const LOG_HISTORY: usize = 2000;

// Keep tab-separated fields visible even though ratatui skips control characters.
fn log_text(value: &serde_json::Value) -> String {
    let text = crate::cli::escape_ctrl(value.as_str().unwrap_or(""));
    if text.contains('\t') { text.replace('\t', "    ") } else { text }
}

impl Ui {
    pub(super) fn append_log(&mut self, frame: &serde_json::Value) {
        let line = match frame["type"].as_str() {
            Some("record") => {
                let r = &frame["record"];
                let ts = crate::util::local_log_time(r["ts_ms"].as_i64(), false);
                let st = r["stream"].as_str().unwrap_or("");
                let color = match st {
                    "stderr" => Color::Red,
                    "event" => Color::Cyan,
                    _ => Color::Reset,
                };
                Line::from(vec![Span::styled(format!("{ts} "), Color::DarkGray), Span::styled(log_text(&r["text"]), color)])
            }
            Some("gap") => Line::styled(
                format!("··· gap {}..{} ({}) ···", frame["from_seq"], frame["to_seq"], log_text(&frame["reason"])),
                Color::Yellow,
            ),
            Some("error") => Line::styled(format!("··· {} ···", log_text(&frame["message"])), Color::Yellow),
            Some("end") => Line::styled("··· source closed ···", Color::DarkGray),
            _ => return,
        };
        self.log_lines.push_back(line);
        if self.log_lines.len() > LOG_HISTORY {
            self.log_lines.pop_front();
            if self.log_paused && self.log_scroll == LOG_HISTORY - 1 {
                self.notice("Paused log record expired from local history".into());
            }
        }
        if self.log_paused {
            self.log_scroll = (self.log_scroll + 1).min(self.log_lines.len());
        }
    }

    pub(super) fn reset_log_scroll(&mut self) {
        self.log_scroll = 0;
        self.log_row_offset = 0;
    }

    pub(super) fn clear_logs(&mut self) {
        self.log_lines.clear();
        self.reset_log_scroll();
    }

    pub(super) fn draw_logs(&mut self, f: &mut Frame, area: Rect) {
        // Search the complete record, including the local time and any text beyond the right edge.
        let needle = self.filter.as_deref().map(str::to_lowercase);
        let matched: Vec<_> = self
            .log_lines
            .iter()
            .enumerate()
            .filter(|(_, line)| needle.as_ref().is_none_or(|needle| line.to_string().to_lowercase().contains(needle)))
            .collect();
        let n = matched.len();
        let title = format!(
            " log: {} {}{}{}{} ",
            self.current_source(),
            if self.log_paused { "[paused]" } else { "[follow]" },
            if self.log_wrap { " [wrap]" } else { "" },
            self.filter.as_ref().map(|f| format!(" [filter: {f} — {n} line(s)]")).unwrap_or_default(),
            if self.zoom > 0 { format!(" [zoom {}]", self.zoom) } else { String::new() }
        );
        let block = self.panel_block(title, area.width);
        let inner = block.inner(area);
        f.render_widget(block, area);
        if inner.is_empty() || matched.is_empty() {
            return;
        }

        let height = usize::from(inner.height);
        self.log_page = inner.height.saturating_sub(1).max(1) as isize;
        let layout = |line| layout_rows(line, usize::from(inner.width), self.log_wrap);
        let cutoff = self.log_lines.len().saturating_sub(self.log_scroll);
        let mut end = matched.partition_point(|(index, _)| *index < cutoff);
        // If the paused record has left the local history, read the oldest available page.
        if self.log_scroll == LOG_HISTORY {
            self.log_row_offset = -(height as isize);
        }
        // PgDn may cross one or more records. Stop at the newest available row.
        while self.log_row_offset < 0 && end < n {
            self.log_row_offset += layout(matched[end].1).len() as isize;
            end += 1;
        }
        let skip = self.log_row_offset.max(0) as usize;

        // Walk backwards only as far as this page needs. If PgUp went past the start,
        // taking the oldest rows of this window keeps the first page full.
        let rows: Vec<_> = matched[..end]
            .iter()
            .rev()
            .flat_map(|&(index, line)| layout(line).into_iter().rev().enumerate().map(move |(offset, range)| (index, offset, range)))
            .take(skip + height)
            .collect();
        let visible = &rows[rows.len().saturating_sub(height)..];
        if self.log_paused
            && let Some((index, offset, _)) = visible.first()
        {
            self.log_scroll = self.log_lines.len() - 1 - index;
            self.log_row_offset = *offset as isize;
        }
        for ((index, _, range), area) in visible.iter().rev().zip(inner.rows()) {
            draw_row(f, area, &self.log_lines[*index], range);
        }
    }
}

enum Row {
    Whole,
    Clipped,
    Wrapped(Range<usize>),
}

fn layout_rows(line: &Line<'_>, width: usize, wrap: bool) -> Vec<Row> {
    if line.width() <= width {
        return vec![Row::Whole];
    }
    if !wrap {
        return vec![Row::Clipped];
    }
    let mut rows = Vec::new();
    wrap_ranges(line.styled_graphemes(Style::default()), width, |range| rows.push(Row::Wrapped(range)));
    rows
}

fn draw_row(f: &mut Frame, area: Rect, line: &Line<'_>, row: &Row) {
    match row {
        Row::Whole => f.render_widget(line, area),
        Row::Clipped => {
            let body = Rect { width: area.width - 1, ..area };
            f.render_widget(line, body);
            f.render_widget(Span::styled("…", Color::Yellow), Rect::new(body.right(), area.y, 1, 1));
        }
        Row::Wrapped(range) => f.render_widget(slice_line(line, range), area),
    }
}

// The timestamp and message can have different colors even when they share one row.
fn slice_line<'a>(line: &'a Line<'_>, range: &Range<usize>) -> Line<'a> {
    let mut pos = 0;
    let mut row = Line::default().style(line.style);
    for span in line {
        let start = range.start.saturating_sub(pos);
        let end = range.end.saturating_sub(pos).min(span.content.len());
        if start < end {
            row.push_span(Span::styled(&span.content[start..end], span.style));
        }
        pos += span.content.len();
    }
    row
}
