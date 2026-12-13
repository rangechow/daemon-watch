//! Resource plots share the same sample times. Each Braille cell holds a 2 × 4 dot grid.
use ratatui::style::{Color, Style};
use ratatui::symbols::braille::BRAILLE;
use ratatui::text::{Line, Span};
use serde_json::Value;

const ROWS: usize = 3;

pub(super) fn append(lines: &mut Vec<Line<'static>>, process: &Value, duration: &str, width: u16) {
    let Some(points) = process["points"].as_array() else { return };
    let Some(span) = process["window"]["span_ms"].as_u64() else { return };
    if width < 22 || points.is_empty() {
        return;
    }
    let paired = width >= 60;
    let columns = usize::from(if paired { (width - 2) / 2 } else { width }).min(120);
    let mut cpu = Vec::with_capacity(points.len());
    let mut rss = Vec::with_capacity(points.len());
    for point in points {
        let Some(t) = point["offset_ms"].as_u64().filter(|&t| t <= span) else {
            continue;
        };
        if let Some(percent) = point["cpu_percent"].as_f64() {
            cpu.push((t, percent));
        }
        if let Some(bytes) = point["rss_bytes"].as_u64() {
            rss.push((t, bytes as f64 / 1_048_576.0));
        }
    }
    let cpu = plot(format!("CPU % · {duration}"), &cpu, span, columns, Color::Cyan);
    let rss = plot(format!("RSS MiB · {duration}"), &rss, span, columns, Color::LightBlue);
    if paired {
        for (left, right) in cpu.into_iter().zip(rss) {
            lines.push(Line::from(vec![left, Span::raw("  "), right]));
        }
    } else {
        lines.extend(cpu.into_iter().chain(rss).map(Line::from));
    }
}

fn plot(title: String, samples: &[(u64, f64)], span: u64, width: usize, color: Color) -> Vec<Span<'static>> {
    let style = Style::default().fg(color);
    let mut lines = vec![Span::styled(format!("{title:^width$}"), style)];
    let Some(&(_, first)) = samples.first() else {
        for text in ["", "-", "", ""] {
            lines.push(Span::styled(format!("{text:^width$}"), style));
        }
        return lines;
    };
    let (min, max) = samples.iter().fold((first, first), |(lo, hi), &(_, n)| (lo.min(n), hi.max(n)));
    // Round the bounds outwards to avoid stretching sub-decimal noise across the full height.
    let (low, high) = if min == max {
        (min, max)
    } else {
        ((min * 10.0).floor() / 10.0, (max * 10.0).ceil() / 10.0)
    };
    let labels = if low == high {
        [String::new(), format!("{low:.1}"), String::new()]
    } else {
        [format!("{high:.1}"), String::new(), format!("{low:.1}")]
    };
    let gutter = labels.iter().map(String::len).max().unwrap_or(0).max(5);
    let columns = width.saturating_sub(gutter + 1).max(1);
    let mut dots = vec![[0_u8; ROWS]; columns];
    for &(offset, n) in samples {
        // A single sample is always at the latest edge. Leave missing intervals blank.
        let time = if span == 0 { 1.0 } else { offset as f64 / span as f64 };
        let level = if low == high { 0.5 } else { (high - n) / (high - low) };
        let x = (time * (columns * 2 - 1) as f64).round() as usize;
        let y = (level * (ROWS * 4 - 1) as f64).round() as usize;
        dots[x / 2][y / 4] |= 1 << (2 * (y % 4) + x % 2);
    }
    for (row, label) in labels.iter().enumerate() {
        let pixels: String = dots.iter().map(|col| BRAILLE[usize::from(col[row])]).collect();
        lines.push(Span::styled(format!("{label:>gutter$}│{pixels}"), style));
    }
    let start = if span == 0 { String::new() } else { format!("-{}s", span / 1000) };
    let axis = "─".repeat(columns.saturating_sub(start.len() + "latest".len()));
    lines.push(Span::styled(format!("{:gutter$}└{start}{axis}latest", ""), style));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_series_keeps_the_actual_timing_and_leaves_gaps_blank() {
        let chart = plot(String::from("CPU"), &[(0, 0.0), (5000, 0.0), (20000, 0.0)], 20000, 26, Color::Cyan);
        let (label, row) = chart[2].content.split_once('│').unwrap();
        assert_eq!(label.trim(), "0.0");
        assert_eq!(row.chars().count(), 20);
        let dots: Vec<usize> = row.chars().enumerate().filter_map(|(i, ch)| (ch != BRAILLE[0]).then_some(i)).collect();
        assert_eq!(dots, [0, 5, 19]);
    }
}
