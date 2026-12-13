use super::*;
use ratatui::{Terminal, backend::TestBackend};

fn append(u: &mut Ui, tx: &tokio::sync::mpsc::Sender<Cmd>, text: &str) {
    u.apply(
        Msg::Log {
            generation: u.log_generation,
            frame: json!({"type":"record","record":{"ts_ms":0,"stream":"stdout","text":text}}),
        },
        tx,
    );
}

// Return just the five rows of log content, excluding the border and status.
fn rows(u: &mut Ui) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(50, 7)).unwrap();
    terminal
        .draw(|f| {
            let area = f.area();
            u.draw_panel(f, area);
        })
        .unwrap();
    let buffer = terminal.backend().buffer();
    (1..6).map(|y| (1..49).map(|x| buffer[(x, y)].symbol()).collect()).collect()
}

#[test]
fn single_line_logs_mark_only_overflow_using_terminal_width() {
    let (mut u, tx, _) = ui();
    // The time and space take 9 of 48 cells, leaving 19 wide characters and one cell.
    append(&mut u, &tx, &format!("{}!", "界".repeat(19)));
    append(&mut u, &tx, &"界".repeat(20));
    append(&mut u, &tx, "next");
    let view = rows(&mut u);
    assert!(view[0].ends_with('!') && !view[0].contains('…'));
    assert_eq!(view[1].matches('界').count(), 19);
    assert!(view[1].ends_with('…'));
    assert!(view[2].contains("next"));
}

#[test]
fn wrapped_paging_reaches_both_ends_of_one_unbroken_record_without_skipping_rows() {
    let (mut u, tx, _) = ui();
    let text: String = ('A'..='Z').flat_map(|c| std::iter::repeat_n(c, 48)).collect();
    append(&mut u, &tx, &format!("^{text}$"));
    u.on_key(key(KeyCode::Char('w')), &tx);
    let tail = rows(&mut u);
    assert!(tail.last().unwrap().contains('$'));
    assert!(!tail.concat().contains('^'));
    for (direction, edge) in [(KeyCode::PageUp, '^'), (KeyCode::PageDown, '$')] {
        let mut seen = rows(&mut u).concat();
        for _ in 0..32 {
            if seen.contains(edge) {
                break;
            }
            u.on_key(key(direction), &tx);
            seen.push_str(&rows(&mut u).concat());
        }
        assert!(seen.contains(edge), "{direction:?} never reached {edge}");
        for marker in 'A'..='Z' {
            assert!(seen.contains(marker), "{direction:?} skipped {marker}");
        }
    }
    assert_eq!(rows(&mut u), tail);
}

#[test]
fn wrapped_follow_keeps_latest_visible_and_paused_view_stable_across_new_records() {
    let (mut u, tx, _) = ui();
    append(&mut u, &tx, &"old-0123456".repeat(60));
    append(&mut u, &tx, "latest");
    u.on_key(key(KeyCode::Char('w')), &tx);
    assert!(rows(&mut u).last().unwrap().contains("latest"));
    u.on_key(key(KeyCode::PageUp), &tx);
    let paused = rows(&mut u);
    assert!(paused.concat().contains("old") && !paused.concat().contains("latest"));
    append(&mut u, &tx, &"new".repeat(180));
    append(&mut u, &tx, "resumed");
    assert_eq!(rows(&mut u), paused);
    u.on_key(key(KeyCode::Char('f')), &tx);
    assert!(rows(&mut u).last().unwrap().contains("resumed"));
}

#[test]
fn wrapping_preserves_tabs_and_wide_graphemes_across_rows() {
    let (mut u, tx, _) = ui();
    append(&mut u, &tx, &format!("{}\t界e\u{301}nd", "x".repeat(34)));
    u.on_key(key(KeyCode::Char('w')), &tx);
    let view = rows(&mut u);
    assert!(view[0].ends_with("x     "), "{view:?}");
    assert!(view[1].starts_with("界 e\u{301}nd"), "{view:?}");
}

#[test]
fn filtering_finds_hidden_text_and_tracks_only_matching_records() {
    let (mut u, tx, _) = ui();
    append(&mut u, &tx, &format!("start-{}-needle", "x".repeat(260)));
    append(&mut u, &tx, "unrelated");
    for c in "/NEEDLE".chars() {
        u.on_key(key(KeyCode::Char(c)), &tx);
    }
    u.on_key(key(KeyCode::Enter), &tx);
    assert!(rows(&mut u)[0].ends_with('…'));
    u.on_key(key(KeyCode::Char('w')), &tx);
    assert!(rows(&mut u).last().unwrap().contains("needle"));
    append(&mut u, &tx, "needle-2");
    assert!(rows(&mut u).last().unwrap().contains("needle-2"));
    u.on_key(key(KeyCode::Char('f')), &tx);
    let paused = rows(&mut u);
    append(&mut u, &tx, "unrelated-2");
    append(&mut u, &tx, "needle-3");
    assert_eq!(rows(&mut u), paused);
    u.on_key(key(KeyCode::PageDown), &tx);
    assert!(rows(&mut u).last().unwrap().contains("needle-3"));
}

#[test]
fn paused_record_eviction_shows_the_oldest_available_page() {
    let (mut u, tx, _) = ui();
    append(&mut u, &tx, "initial");
    u.on_key(key(KeyCode::Char('f')), &tx);
    for index in 0..2001 {
        append(&mut u, &tx, &format!("record-{index}"));
    }
    let view = rows(&mut u);
    assert!(view[0].contains("record-1 ") && view[4].contains("record-5 "), "{view:?}");
    assert!(u.log_paused);
    u.on_key(key(KeyCode::Char('f')), &tx);
    assert!(rows(&mut u)[4].contains("record-2000"));
}
