//! Keep the bottom of the log view anchored to a record and a row within that record.
use super::Ui;
use super::search::highlight;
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
            self.log_search.evict();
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
        self.log_search = Default::default();
        self.reset_log_scroll();
    }

    pub(super) fn draw_logs(&mut self, f: &mut Frame, area: Rect) {
        // Search the complete record, including the local time and any text beyond the right edge.
        self.log_search.sync(&self.log_query, &self.log_lines);
        let cutoff = self.log_lines.len().saturating_sub(self.log_scroll);
        let current = self.log_search.location(cutoff);
        let title = format!(
            "{} log: {} {}{}{} ",
            self.log_search.label(cutoff),
            self.current_source(),
            if self.log_paused { "[paused]" } else { "[follow]" },
            if self.log_wrap { " [wrap]" } else { "" },
            if self.zoom > 0 { format!(" [zoom {}]", self.zoom) } else { String::new() }
        );
        let block = self.panel_block(title, area.width);
        let inner = block.inner(area);
        f.render_widget(block, area);
        if inner.is_empty() || self.log_lines.is_empty() {
            return;
        }

        let height = usize::from(inner.height);
        self.log_page = inner.height.saturating_sub(1).max(1) as isize;
        let layout = |line| layout_rows(line, usize::from(inner.width), self.log_wrap);
        // Reveal once per jump or reflow, then let the existing bottom anchor hold
        // the page in place as new records arrive.
        let mut end = cutoff;
        if self.log_search.should_reveal(inner.width, inner.height)
            && let Some((record, ordinal)) = current
        {
            let line = &self.log_lines[record];
            let ranges = self.log_search.ranges(record, line);
            if let Some(hit) = ranges.get(ordinal) {
                let rows = layout(line);
                let row = rows
                    .iter()
                    .position(|r| matches!(r, Row::Wrapped(range) if range.contains(&hit.start)))
                    .unwrap_or(0);
                // Center the hit in screen rows. Near the start of history,
                // use the extra space for more of the following context.
                let middle = (height - 1) / 2;
                let mut before = row;
                for previous in self.log_lines.iter().take(record).rev() {
                    if before >= middle {
                        break;
                    }
                    before += layout(previous).len();
                }
                let below = height - 1 - before.min(middle);
                end = record + 1;
                self.log_row_offset = (rows.len() - 1 - row) as isize - below as isize;
            }
        }
        // If the paused record has left the local history, read the oldest available page.
        if self.log_scroll == LOG_HISTORY && end == 0 {
            self.log_row_offset = -(height as isize);
        }
        // PgDn may cross one or more records. Stop at the newest available row.
        while self.log_row_offset < 0 && end < self.log_lines.len() {
            self.log_row_offset += layout(&self.log_lines[end]).len() as isize;
            end += 1;
        }
        let skip = self.log_row_offset.max(0) as usize;

        // Walk backwards only as far as this page needs. If PgUp went past the start,
        // taking the oldest rows of this window keeps the first page full.
        let rows: Vec<_> = self
            .log_lines
            .iter()
            .take(end)
            .enumerate()
            .rev()
            .flat_map(|(index, line)| layout(line).into_iter().rev().enumerate().map(move |(offset, range)| (index, offset, range)))
            .take(skip + height)
            .collect();
        let visible = &rows[rows.len().saturating_sub(height)..];
        if self.log_paused
            && let Some((index, offset, _)) = visible.first()
        {
            self.log_scroll = self.log_lines.len() - 1 - index;
            self.log_row_offset = *offset as isize;
        }
        let mut cached = None;
        let mut hits = Vec::new();
        for ((index, _, row), area) in visible.iter().rev().zip(inner.rows()) {
            let line = &self.log_lines[*index];
            if cached != Some(index) {
                cached = Some(index);
                hits = self.log_search.ranges(*index, line);
            }
            let active = current.filter(|(record, _)| record == index).and_then(|(_, ordinal)| hits.get(ordinal));
            draw_row(f, area, line, row, &hits, active, self.log_search.pinned());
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

fn draw_row(f: &mut Frame, area: Rect, line: &Line<'_>, row: &Row, hits: &[Range<usize>], active: Option<&Range<usize>>, reveal: bool) {
    match row {
        Row::Whole if hits.is_empty() => f.render_widget(line, area),
        Row::Whole => f.render_widget(slice_line(line, 0..usize::MAX, hits, active), area),
        Row::Wrapped(range) => f.render_widget(slice_line(line, range.clone(), hits, active), area),
        Row::Clipped => {
            // Keep single-line mode. A jump can temporarily shift just this row
            // to a match that would otherwise be hidden behind the ellipsis.
            if hits.is_empty() {
                let body = Rect { width: area.width - 1, ..area };
                f.render_widget(line, body);
                f.render_widget(Span::styled("…", Color::Yellow), Rect::new(body.right(), area.y, 1, 1));
                return;
            }
            let width = usize::from(area.width);
            let mut range = window(line, 0, width - 1);
            let mut body = area;
            if reveal
                && let Some(hit) = active
                && hit.end > range.end
                && width > 1
            {
                range = window(line, hit.start, width - 1);
                f.render_widget(Span::styled("…", Color::Yellow), Rect { width: 1, ..area });
                body.x += 1;
                body.width -= 1;
            } else {
                body.width -= 1;
                f.render_widget(Span::styled("…", Color::Yellow), Rect::new(body.right(), area.y, 1, 1));
            }
            f.render_widget(slice_line(line, range, hits, active), body);
        }
    }
}

fn window(line: &Line<'_>, offset: usize, width: usize) -> Range<usize> {
    let (mut start, mut end, mut columns) = (0, 0, 0);
    for g in line.styled_graphemes(Style::default()) {
        if end + g.symbol.len() <= offset {
            end += g.symbol.len();
            start = end;
            continue;
        }
        columns += Span::raw(g.symbol).width();
        if columns > width {
            break;
        }
        end += g.symbol.len();
    }
    start..end
}

// Keep the original timestamp and message styles outside the highlighted text.
fn slice_line<'a>(line: &'a Line<'_>, range: Range<usize>, hits: &[Range<usize>], active: Option<&Range<usize>>) -> Line<'a> {
    let mut pos = 0;
    let mut row = Line::default().style(line.style);
    for span in line {
        let start = range.start.saturating_sub(pos);
        let end = range.end.saturating_sub(pos).min(span.content.len());
        if start < end {
            row.spans.extend(highlight(&span.content[start..end], pos + start, hits, active, span.style));
        }
        pos += span.content.len();
    }
    row
}
