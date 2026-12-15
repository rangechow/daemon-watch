//! Literal, case-insensitive search shared by the log and configuration panes.
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;
use regex::{Regex, RegexBuilder};
use std::ops::Range;

pub(super) struct Pattern(Regex);

impl Pattern {
    pub(super) fn new(query: &str) -> Option<Self> {
        if query.is_empty() {
            return None;
        }
        // Match against the original string. Lowercasing a copy can change UTF-8 offsets.
        RegexBuilder::new(&regex::escape(query)).case_insensitive(true).build().ok().map(Self)
    }

    pub(super) fn count(&self, text: &str) -> usize {
        self.0.find_iter(text).count()
    }

    pub(super) fn ranges(&self, text: &str) -> Vec<Range<usize>> {
        self.0.find_iter(text).map(|m| m.range()).collect()
    }
}

pub(super) fn advance(current: Option<usize>, len: usize, backwards: bool) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(match (current, backwards) {
        (Some(i), false) => (i + 1) % len,
        (Some(i), true) if i > 0 => i - 1,
        (_, true) => len - 1,
        (None, false) => 0,
    })
}

/// Paint only the visible part of each match. A grapheme may contain several matched
/// code points, but must stay in one span for the terminal to render it correctly.
pub(super) fn highlight<'a>(text: &'a str, offset: usize, matches: &[Range<usize>], active: Option<&Range<usize>>, base: Style) -> Vec<Span<'a>> {
    let mut next = matches.partition_point(|m| m.end <= offset);
    if matches.get(next).is_none_or(|m| m.start >= offset + text.len()) {
        return vec![Span::styled(text, base)];
    }
    let mut spans = Vec::new();
    let (mut start, mut pos, mut style) = (0, 0, base);
    for g in Span::raw(text).styled_graphemes(base) {
        let left = offset + pos;
        let right = left + g.symbol.len();
        while matches.get(next).is_some_and(|m| m.end <= left) {
            next += 1;
        }
        let paint = if active.is_some_and(|m| m.start < right && m.end > left) {
            base.fg(Color::Black).bg(Color::LightYellow).add_modifier(Modifier::BOLD)
        } else if matches.get(next).is_some_and(|m| m.start < right) {
            base.fg(Color::White).bg(Color::Blue)
        } else {
            base
        };
        if style != paint {
            if start < pos {
                spans.push(Span::styled(&text[start..pos], style));
            }
            start = pos;
            style = paint;
        }
        pos += g.symbol.len();
    }
    spans.push(Span::styled(&text[start..], style));
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_folding_keeps_original_offsets_and_metacharacters_are_literal() {
        let text = "K.+ k.+ Kxx";
        let ranges = Pattern::new("k.+").unwrap().ranges(text);
        assert_eq!(ranges, [0..5, 6..9]);
        assert_eq!(&text[ranges[0].clone()], "K.+");
        assert!(Pattern::new("").is_none());
        assert_eq!(advance(None, 0, false), None);
        assert_eq!(advance(Some(0), 3, true), Some(2));
        assert_eq!(advance(Some(2), 3, false), Some(0));
    }

    #[test]
    fn highlight_does_not_split_graphemes_or_forget_partial_matches() {
        let text = "e\u{301}中文";
        let ranges = [0..1, 3..9];
        let spans = highlight(text, 0, &ranges, Some(&ranges[0]), Style::default());
        assert_eq!(spans[0].content, "e\u{301}");
        assert_eq!(spans[0].style.bg, Some(Color::LightYellow));
        assert_eq!(spans[1].style.bg, Some(Color::Blue));
        let tail = highlight(&text[6..], 6, &ranges, Some(&ranges[1]), Style::default());
        assert_eq!(tail[0].style.bg, Some(Color::LightYellow));
    }
}
