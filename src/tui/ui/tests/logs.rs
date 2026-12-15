use super::*;
use ratatui::{Terminal, backend::TestBackend, buffer::Buffer, style::Color};

fn log_view() -> (Ui, tokio::sync::mpsc::Sender<Cmd>) {
    let (mut u, tx, _) = ui();
    u.on_key(key(KeyCode::Left), &tx);
    (u, tx)
}

fn append(u: &mut Ui, tx: &tokio::sync::mpsc::Sender<Cmd>, text: &str) {
    u.apply(
        Msg::Log {
            generation: u.log_generation,
            frame: json!({"type":"record","record":{"ts_ms":0,"stream":"stdout","text":text}}),
        },
        tx,
    );
}

fn panel(u: &mut Ui) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(50, 7)).unwrap();
    terminal
        .draw(|f| {
            let area = f.area();
            u.draw_panel(f, area);
        })
        .unwrap();
    terminal.backend().buffer().clone()
}

// Return just the five rows of log content, excluding the border and status.
fn rows(u: &mut Ui) -> Vec<String> {
    let buffer = panel(u);
    (1..6).map(|y| (1..49).map(|x| buffer[(x, y)].symbol()).collect()).collect()
}

fn highlighted(buffer: &Buffer, color: Color) -> String {
    buffer.content.iter().filter(|cell| cell.bg == color).map(|cell| cell.symbol()).collect()
}

fn search_logs(u: &mut Ui, tx: &tokio::sync::mpsc::Sender<Cmd>, pattern: &str) {
    for c in std::iter::once('/').chain(pattern.chars()) {
        u.on_key(key(KeyCode::Char(c)), tx);
    }
    u.on_key(key(KeyCode::Enter), tx);
}

fn with_sources(sources: &[&str]) -> Msg {
    let mut snapshot = state(&["b", "a"]);
    snapshot["items"][0]["log_sources"] = json!(sources);
    Msg::Snapshot(snapshot)
}

#[test]
fn log_source_menu_preselects_the_current_tab_and_works_read_only() {
    let (mut u, tx, mut rx) = ui();
    u.read_only = true;
    u.apply(with_sources(&["svc:b", "svc:b:main", "svc:b:hooks"]), &tx);
    u.on_key(key(KeyCode::Char('l')), &tx);
    assert_eq!(u.focus, Focus::List, "the shortcut is local to Logs");
    u.on_key(key(KeyCode::Left), &tx);
    for _ in 0..6 {
        u.on_key(key(KeyCode::Tab), &tx);
    }
    assert_eq!(u.current_source(), "svc:b:main");
    let before = u.context();
    u.on_key(key(KeyCode::Char('l')), &tx);
    assert!(u.is_log_source_menu() && render(&mut u).contains("Log sources"));
    assert_eq!(u.menu_index, 1);
    let labels: Vec<_> = u.menu.iter().map(|item| item.label.as_str()).collect();
    assert_eq!(labels, ["svc:b", "svc:b:main", "svc:b:hooks", "svc:b:actions", "events"]);
    for (code, index) in [
        (KeyCode::Down, 2),
        (KeyCode::Char('j'), 3),
        (KeyCode::Up, 2),
        (KeyCode::Char('k'), 1),
        (KeyCode::Down, 2),
    ] {
        u.on_key(key(code), &tx);
        assert_eq!(u.menu_index, index);
        assert_eq!(u.context(), before);
    }
    u.on_key(key(KeyCode::Enter), &tx);
    assert_eq!(u.focus, Focus::List);
    assert_eq!(u.current_source(), "svc:b:hooks");
    u.on_key(key(KeyCode::Tab), &tx);
    assert_eq!(u.current_source(), "svc:b:actions");
    assert!(rx.try_recv().is_err());
}

#[test]
fn log_source_menu_scrolls_to_the_ends_and_cancels_without_service_actions() {
    let (mut u, tx, mut rx) = ui();
    let mut snapshot = state(&["b", "a"]);
    snapshot["items"][0]["log_sources"] = json!((0..40).map(|i| format!("svc:b:file-{i:02}")).collect::<Vec<_>>());
    u.apply(Msg::Snapshot(snapshot), &tx);
    u.on_key(key(KeyCode::Left), &tx);
    let before = u.context();
    for cancel in [KeyCode::Esc, KeyCode::Char('l')] {
        u.on_key(key(KeyCode::Char('l')), &tx);
        u.on_key(key(KeyCode::End), &tx);
        assert_eq!(u.menu[u.menu_index].label, "events");
        assert!(render(&mut u).contains("svc:b:file-39"));
        u.on_key(key(KeyCode::Home), &tx);
        assert_eq!(u.menu_index, 0);
        u.on_key(key(KeyCode::Up), &tx);
        assert_eq!(u.menu[u.menu_index].label, "events");
        for c in ['s', 'x', 'r', 'L', 'p', ' ', 'm'] {
            u.on_key(key(KeyCode::Char(c)), &tx);
        }
        assert!(u.is_log_source_menu());
        u.on_key(key(cancel), &tx);
        assert_eq!(u.focus, Focus::List);
        assert_eq!(u.context(), before);
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn log_source_confirmation_rechecks_the_service_and_source_after_refresh() {
    let (mut u, tx) = log_view();
    u.apply(with_sources(&["svc:b:first", "svc:b:second"]), &tx);
    u.on_key(key(KeyCode::Char('l')), &tx);
    u.on_key(key(KeyCode::Down), &tx);
    u.apply(with_sources(&["svc:b:first", "svc:b:new", "svc:b:second"]), &tx);
    u.on_key(key(KeyCode::Enter), &tx);
    assert_eq!(u.current_source(), "svc:b:second");

    u.on_key(key(KeyCode::Char('l')), &tx);
    u.on_key(key(KeyCode::Home), &tx);
    u.apply(with_sources(&["svc:b:replacement", "svc:b:new", "svc:b:second"]), &tx);
    u.on_key(key(KeyCode::Enter), &tx);
    assert_eq!(u.focus, Focus::List);
    assert_eq!(u.current_source(), "svc:b:second");

    // Even the shared events entry belongs to the service selection that opened the menu.
    u.on_key(key(KeyCode::Char('l')), &tx);
    u.on_key(key(KeyCode::End), &tx);
    u.apply(Msg::Snapshot(state(&["a"])), &tx);
    assert!(u.selected.is_none());
    let before = u.context();
    u.on_key(key(KeyCode::Enter), &tx);
    assert_eq!(u.focus, Focus::List);
    assert_eq!(u.context(), before);
}

#[test]
fn single_line_logs_mark_only_overflow_using_terminal_width() {
    let (mut u, tx) = log_view();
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
    let (mut u, tx) = log_view();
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
    let (mut u, tx) = log_view();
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
    let (mut u, tx) = log_view();
    append(&mut u, &tx, &format!("{}\t界e\u{301}nd", "x".repeat(34)));
    u.on_key(key(KeyCode::Char('w')), &tx);
    let view = rows(&mut u);
    assert!(view[0].ends_with("x     "), "{view:?}");
    assert!(view[1].starts_with("界 e\u{301}nd"), "{view:?}");
}

#[test]
fn live_and_confirmed_search_keep_all_rows_even_when_nothing_matches() {
    let (mut u, tx) = log_view();
    for text in ["start", "before", "target", "after", "end"] {
        append(&mut u, &tx, text);
    }
    let original = rows(&mut u);
    for c in "/TaR".chars() {
        u.on_key(key(KeyCode::Char(c)), &tx);
        assert_eq!(rows(&mut u), original);
    }
    assert_eq!(highlighted(&panel(&mut u), Color::LightYellow), "tar");
    u.on_key(key(KeyCode::Enter), &tx);
    assert_eq!(rows(&mut u), original);
    assert_eq!(highlighted(&panel(&mut u), Color::LightYellow), "tar");
    append(&mut u, &tx, "new unrelated record");
    let latest = rows(&mut u);
    assert_eq!(latest[..4], original[1..]);
    assert!(latest[4].contains("new unrelated record"));
    search_logs(&mut u, &tx, "missing");
    assert!(render(&mut u).contains("[no matches]"));
    assert_eq!(rows(&mut u), latest);
    assert!(highlighted(&panel(&mut u), Color::LightYellow).is_empty());
    for c in ['n', 'N'] {
        u.on_key(key(KeyCode::Char(c)), &tx);
        assert_eq!(rows(&mut u), latest);
    }
}

#[test]
fn jumps_center_each_hit_with_unmatched_context_and_follow_returns_to_the_tail() {
    let (mut u, tx) = log_view();
    for index in 0..25 {
        let text = match index {
            4 => "first HIT".to_owned(),
            15 => "second hit".to_owned(),
            _ => format!("context-{index:02}"),
        };
        append(&mut u, &tx, &text);
    }
    let tail = rows(&mut u);
    search_logs(&mut u, &tx, "hit");
    assert_eq!(rows(&mut u), tail);
    for (ch, index, active) in [('n', 4, "HIT"), ('N', 15, "hit")] {
        u.on_key(key(KeyCode::Char(ch)), &tx);
        let page = rows(&mut u);
        assert!(page[2].contains(active), "{page:?}");
        assert_eq!(highlighted(&panel(&mut u), Color::LightYellow), active);
        for offset in [0usize, 1, 3, 4] {
            assert!(page[offset].contains(&format!("context-{:02}", index + offset - 2)), "{page:?}");
        }
        append(&mut u, &tx, "still streaming");
        assert_eq!(rows(&mut u), page);
    }
    let page = rows(&mut u);
    u.on_key(key(KeyCode::Esc), &tx);
    assert_eq!(rows(&mut u), page);
    assert!(highlighted(&panel(&mut u), Color::LightYellow).is_empty());
    u.on_key(key(KeyCode::Char('f')), &tx);
    append(&mut u, &tx, "newest");
    assert!(rows(&mut u)[4].contains("newest"));
}

#[test]
fn resumed_session_uses_the_saved_filter_as_a_highlight_only() {
    let (mut u, tx) = log_view();
    u.session["context"] = json!({"selected":"b", "panel":"logs", "filter":"timeout"});
    u.restore_context();
    for line in ["connecting", "TIMEOUT", "retrying"] {
        append(&mut u, &tx, line);
    }
    let page = rows(&mut u);
    assert!(page[0].contains("connecting") && page[1].contains("TIMEOUT") && page[2].contains("retrying"));
    assert_eq!(highlighted(&panel(&mut u), Color::LightYellow), "TIMEOUT");
    assert_eq!(u.context()["filter"], "timeout");
}

#[test]
fn editing_and_clearing_search_preserve_a_manually_paged_wrapped_record() {
    let (mut u, tx) = log_view();
    let text: String = ('A'..='Z').flat_map(|c| std::iter::repeat_n(c, 48)).collect();
    append(&mut u, &tx, &text);
    append(&mut u, &tx, "latest");
    u.on_key(key(KeyCode::Char('w')), &tx);
    let tail = rows(&mut u);
    u.on_key(key(KeyCode::PageUp), &tx);
    let page = rows(&mut u);
    assert_ne!(page, tail);
    for c in "/latest".chars() {
        u.on_key(key(KeyCode::Char(c)), &tx);
        assert_eq!(rows(&mut u), page);
    }
    u.on_key(key(KeyCode::Enter), &tx);
    assert_eq!(rows(&mut u), page);
    u.on_key(key(KeyCode::Esc), &tx);
    assert_eq!(rows(&mut u), page);
    append(&mut u, &tx, "still paused");
    assert_eq!(rows(&mut u), page);
}

#[test]
fn searching_wrapped_logs_keeps_unmatched_rows_in_follow_and_manual_paging() {
    let (mut u, tx) = log_view();
    append(&mut u, &tx, &format!("start-{}-needle", "x".repeat(260)));
    append(&mut u, &tx, "unrelated");
    search_logs(&mut u, &tx, "NEEDLE");
    assert!(rows(&mut u)[0].ends_with('…'));
    u.on_key(key(KeyCode::Char('w')), &tx);
    let page = rows(&mut u);
    assert!(page[3].contains("needle") && page[4].contains("unrelated"));
    append(&mut u, &tx, "needle-2");
    assert!(rows(&mut u).last().unwrap().contains("needle-2"));
    u.on_key(key(KeyCode::Char('f')), &tx);
    let paused = rows(&mut u);
    append(&mut u, &tx, "unrelated-2");
    append(&mut u, &tx, "needle-3");
    assert_eq!(rows(&mut u), paused);
    u.on_key(key(KeyCode::PageDown), &tx);
    let page = rows(&mut u);
    assert!(page[3].contains("unrelated-2") && page[4].contains("needle-3"));
}

#[test]
fn literal_search_cycles_occurrences_within_and_between_records() {
    let (mut u, tx) = log_view();
    for text in ["a.NEEDLE + .needle", "xNeedle", "b.Needle"] {
        append(&mut u, &tx, text);
    }
    search_logs(&mut u, &tx, ".nEeDle");
    let view = render(&mut u);
    assert!(view.contains("[follow]") && view.contains("[3/3]") && view.contains("xNeedle"));
    assert_eq!(highlighted(&panel(&mut u), Color::LightYellow), ".Needle");
    for (ch, count, active) in [('n', 1, ".NEEDLE"), ('n', 2, ".needle"), ('N', 1, ".NEEDLE"), ('N', 3, ".Needle")] {
        u.on_key(key(KeyCode::Char(ch)), &tx);
        let view = render(&mut u);
        assert!(view.contains("[paused]") && view.contains(&format!("[{count}/3]")));
        let buffer = panel(&mut u);
        assert_eq!(highlighted(&buffer, Color::LightYellow), active);
        if count == 1 {
            assert!(highlighted(&buffer, Color::Blue).contains(".needle"));
        }
    }
    u.on_key(key(KeyCode::Esc), &tx);
    assert!(rows(&mut u).concat().contains("xNeedle"));
    assert!(highlighted(&panel(&mut u), Color::LightYellow).is_empty());
}

#[test]
fn paused_match_survives_incoming_records_and_navigation_recovers_after_eviction() {
    let (mut u, tx) = log_view();
    append(&mut u, &tx, "old HIT");
    append(&mut u, &tx, "new Hit");
    search_logs(&mut u, &tx, "hit");
    u.on_key(key(KeyCode::Char('N')), &tx);
    let paused = rows(&mut u);
    append(&mut u, &tx, "unrelated");
    append(&mut u, &tx, "latest hit");
    assert_eq!(rows(&mut u), paused);
    assert_eq!(highlighted(&panel(&mut u), Color::LightYellow), "HIT");
    assert!(render(&mut u).contains("[1/3]"));
    u.on_key(key(KeyCode::Char('f')), &tx);
    let view = render(&mut u);
    assert!(view.contains("[follow]") && view.contains("[3/3]"));
    assert_eq!(highlighted(&panel(&mut u), Color::LightYellow), "hit");

    u.on_key(key(KeyCode::Char('n')), &tx);
    for _ in 0..2000 {
        append(&mut u, &tx, "unrelated");
    }
    assert!(render(&mut u).contains("[no matches]"));
    append(&mut u, &tx, "hIt");
    append(&mut u, &tx, "hiT");
    u.on_key(key(KeyCode::Char('n')), &tx);
    let first = highlighted(&panel(&mut u), Color::LightYellow);
    u.on_key(key(KeyCode::Char('N')), &tx);
    let second = highlighted(&panel(&mut u), Color::LightYellow);
    assert!(!first.is_empty() && !second.is_empty() && first != second);
}

#[test]
fn navigation_reveals_clipped_and_wrapped_matches_in_one_long_record() {
    let (mut u, tx) = log_view();
    // Prefix occupies 45 of 48 cells including the timestamp. The first match spans two rows.
    append(&mut u, &tx, &format!("界{}NEEDLE{}needle", "x".repeat(34), "y".repeat(620)));
    search_logs(&mut u, &tx, "needle");
    assert!(rows(&mut u)[0].ends_with('…'));
    u.on_key(key(KeyCode::Char('N')), &tx);
    u.on_key(key(KeyCode::Char('n')), &tx);
    assert!(rows(&mut u)[0].contains("needle"));
    assert_eq!(highlighted(&panel(&mut u), Color::LightYellow), "needle");
    u.on_key(key(KeyCode::Char('w')), &tx);
    u.on_key(key(KeyCode::Char('n')), &tx);
    assert_eq!(highlighted(&panel(&mut u), Color::LightYellow), "NEEDLE");
    u.on_key(key(KeyCode::PageDown), &tx);
    let paged = rows(&mut u);
    assert!(!paged.concat().contains("NEE"));
    assert_eq!(rows(&mut u), paged);
    u.on_key(key(KeyCode::Char('N')), &tx);
    assert_eq!(highlighted(&panel(&mut u), Color::LightYellow), "needle");
}

#[test]
fn clearing_logs_keeps_the_search_but_drops_old_matches() {
    let (mut u, tx) = log_view();
    append(&mut u, &tx, "old HIT Hit");
    search_logs(&mut u, &tx, "hit");
    u.on_key(key(KeyCode::Char('n')), &tx);
    u.on_key(key(KeyCode::Char('C')), &tx);
    assert!(render(&mut u).contains("[no matches]"));
    assert!(highlighted(&panel(&mut u), Color::LightYellow).is_empty());
    u.log_generation += 1;
    u.apply(
        Msg::Log {
            generation: u.log_generation - 1,
            frame: json!({"type":"record","record":{"text":"stale HIT"}}),
        },
        &tx,
    );
    append(&mut u, &tx, "fresh hit");
    u.on_key(key(KeyCode::Char('n')), &tx);
    assert!(render(&mut u).contains("[1/1]"));
    assert_eq!(highlighted(&panel(&mut u), Color::LightYellow), "hit");
}

#[test]
fn paused_record_eviction_shows_the_oldest_available_page() {
    let (mut u, tx) = log_view();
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
