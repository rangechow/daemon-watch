//! Split display text on grapheme boundaries without trimming whitespace.
use ratatui::text::{Span, StyledGrapheme};
use std::ops::Range;

/// The input must have control characters escaped and tabs expanded before layout.
/// Ratatui excludes controls from its grapheme iterator, which would shift the byte ranges.
pub(super) fn wrap_ranges<'a>(graphemes: impl Iterator<Item = StyledGrapheme<'a>>, width: usize, mut emit: impl FnMut(Range<usize>)) {
    let (mut start, mut end, mut columns) = (0, 0, 0);
    for g in graphemes {
        let size = Span::raw(g.symbol).width();
        if columns > 0 && columns + size > width {
            emit(start..end);
            start = end;
            columns = 0;
        }
        columns += size;
        end += g.symbol.len();
    }
    emit(start..end);
}
