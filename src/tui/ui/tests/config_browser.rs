use super::*;
use ratatui::{Terminal, backend::TestBackend};

fn snapshot(revision: &str) -> Value {
    let mut s = state(&["b", "a"]);
    s["config_revision"] = json!(revision);
    s["items"][0]["config_sources"] = json!(["main", "extra"]);
    s
}

fn request(rx: &mut tokio::sync::mpsc::Receiver<Cmd>, expected_source: &str, expected_path: &str) -> u64 {
    request_for(rx, "b", expected_source, expected_path)
}

fn request_for(rx: &mut tokio::sync::mpsc::Receiver<Cmd>, expected_service: &str, expected_source: &str, expected_path: &str) -> u64 {
    let Cmd::Browse {
        service,
        source,
        path,
        generation,
        revision,
    } = rx.try_recv().unwrap()
    else {
        panic!("expected a config read")
    };
    assert_eq!(service, expected_service);
    assert_eq!(source, expected_source);
    assert_eq!(path, expected_path);
    assert_eq!(revision, "rev");
    generation
}

fn file(generation: u64, text: &str) -> Msg {
    Msg::ConfigFile {
        generation,
        result: Ok(json!({"kind":"file","root":"/conf/very-long-configuration-directory","text":text,"truncated":true})),
    }
}

fn directory(generation: u64, names: &[&str]) -> Msg {
    let entries: Vec<_> = names
        .iter()
        .map(|name| json!({"directory":name.ends_with('/'), "name":name.trim_end_matches('/')}))
        .collect();
    Msg::ConfigFile {
        generation,
        result: Ok(json!({"kind":"directory", "root":"/conf", "entries":entries})),
    }
}

#[test]
fn arrows_move_between_logs_detail_and_config_without_wrapping() {
    let (mut u, tx, mut rx) = ui();
    u.apply(Msg::Snapshot(snapshot("rev")), &tx);
    let view = render(&mut u);
    assert!(view.contains("← Logs  Detail  Config →") && view.contains("detail: b"));
    u.on_key(key(KeyCode::Left), &tx);
    u.on_key(key(KeyCode::Left), &tx);
    u.on_key(key(KeyCode::Char('c')), &tx);
    assert!(render(&mut u).contains("log: svc:b"));
    u.on_key(key(KeyCode::Right), &tx);
    assert!(render(&mut u).contains("detail: b"));
    assert!(rx.try_recv().is_err());

    u.on_key(key(KeyCode::Right), &tx);
    let first = request(&mut rx, "main", "");
    u.on_key(key(KeyCode::Right), &tx);
    u.on_key(key(KeyCode::Char('c')), &tx);
    assert!(render(&mut u).contains("config: b:main"));
    assert_eq!(u.context()["panel"], "detail");
    assert!(rx.try_recv().is_err());

    u.on_key(key(KeyCode::Left), &tx);
    assert!(render(&mut u).contains("detail: b"));
    u.on_key(key(KeyCode::Right), &tx);
    let second = request(&mut rx, "main", "");
    u.apply(file(first, "stale-preview"), &tx);
    assert!(!render(&mut u).contains("stale-preview"));
    u.apply(file(second, "current-preview"), &tx);
    assert!(render(&mut u).contains("current-preview"));
    u.on_key(key(KeyCode::Esc), &tx);
    assert!(render(&mut u).contains("detail: b"));
    assert!(u.notices.is_empty());
    assert!(rx.try_recv().is_err());
}

#[test]
fn automatic_preview_and_cached_list_preserve_service_targets_and_background_logs() {
    let (mut u, tx, mut rx) = ui();
    u.apply(Msg::Snapshot(snapshot("rev")), &tx);
    u.marked.insert("a".into());
    u.log_query = "while browsing".into();
    u.log_wrap = true;
    let context = u.context();
    u.on_key(key(KeyCode::Right), &tx);
    let generation = request(&mut rx, "main", "");
    u.apply(directory(generation, &["app/", "secret name.ini", "next.ini"]), &tx);
    assert!(!render(&mut u).contains("app/"));
    let generation = request(&mut rx, "main", "secret name.ini");
    u.apply(file(generation, "key=private"), &tx);
    let preview = render(&mut u);
    assert!(preview.contains("key=private") && !preview.contains("next.ini"));
    u.apply(
        Msg::Log {
            generation: u.log_generation,
            frame: json!({"type":"record","record":{"text":"received while browsing"}}),
        },
        &tx,
    );
    for c in ['f', 'w', 'C', 's', 'r', 'x', 'L', 'p', 'X', ' ', 'm'] {
        u.on_key(key(KeyCode::Char(c)), &tx);
    }
    for cancel in [KeyCode::Char('l'), KeyCode::Esc] {
        u.on_key(key(KeyCode::Char('l')), &tx);
        assert!(render(&mut u).contains("▶ secret name.ini"));
        u.on_key(key(KeyCode::Down), &tx);
        assert!(render(&mut u).contains("▶ next.ini"));
        u.on_key(key(cancel), &tx);
        assert!(render(&mut u).contains("key=private"));
    }
    assert_eq!(u.context(), context);
    assert!(rx.try_recv().is_err());
    u.on_key(key(KeyCode::Esc), &tx);
    assert!(u.browser.is_none());
    assert!(render(&mut u).contains("detail: b"));
    u.on_key(key(KeyCode::Left), &tx);
    assert!(render(&mut u).contains("received while browsing"));
    assert!(u.log_wrap);
    assert_eq!(u.targets(), ["a"]);
}

#[test]
fn empty_or_folder_only_sources_do_not_recurse_or_show_the_list_until_requested() {
    for entries in [&[][..], &["nested/"][..]] {
        let (mut u, tx, mut rx) = ui();
        u.apply(Msg::Snapshot(snapshot("rev")), &tx);
        u.on_key(key(KeyCode::Right), &tx);
        u.apply(directory(request(&mut rx, "main", ""), entries), &tx);
        let view = render(&mut u);
        assert!(
            view.contains("No files here") && view.contains("l to browse") && !view.contains("nested/"),
            "{view}"
        );
        u.on_key(key(KeyCode::Char('l')), &tx);
        if !entries.is_empty() {
            assert!(render(&mut u).contains("▶ nested/"));
        }
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn list_navigation_stays_in_the_picker_and_tab_cycles_files_in_the_selected_directory() {
    let (mut u, tx, mut rx) = ui();
    u.apply(Msg::Snapshot(snapshot("rev")), &tx);
    u.on_key(key(KeyCode::Right), &tx);
    let root = ["profiles/", "outside.ini"];
    u.apply(directory(request(&mut rx, "main", ""), &root), &tx);
    u.apply(file(request(&mut rx, "main", "outside.ini"), "root preview"), &tx);
    u.on_key(key(KeyCode::Char('l')), &tx);
    u.on_key(key(KeyCode::Char('k')), &tx);
    assert!(render(&mut u).contains("▶ profiles/"));
    u.on_key(key(KeyCode::Enter), &tx);
    let names = ["other/", "z.ini", "a.ini", "more/", "0.ini"];
    u.apply(directory(request(&mut rx, "main", "profiles"), &names), &tx);
    assert!(render(&mut u).contains("▶ other/"));
    assert!(rx.try_recv().is_err());
    u.on_key(key(KeyCode::Char('j')), &tx);
    u.on_key(key(KeyCode::Char('j')), &tx);
    assert!(render(&mut u).contains("▶ a.ini"));
    u.on_key(key(KeyCode::Enter), &tx);
    u.apply(file(request(&mut rx, "main", "profiles/a.ini"), "original"), &tx);
    search(&mut u, &tx, "original");
    u.on_key(key(KeyCode::Enter), &tx);

    u.on_key(key(KeyCode::Tab), &tx);
    let pending = request(&mut rx, "main", "profiles/0.ini");
    assert!(!u.browser.as_ref().unwrap().has_search());
    u.on_key(key(KeyCode::Tab), &tx);
    let current = request(&mut rx, "main", "profiles/z.ini");
    u.apply(file(current, "current-preview"), &tx);
    u.apply(file(pending, "stale-preview"), &tx);
    let view = render(&mut u);
    assert!(view.contains("profiles/z.ini") && view.contains("current-preview") && !view.contains("stale-preview"));

    u.on_key(key(KeyCode::Char('l')), &tx);
    assert!(render(&mut u).contains("▶ z.ini"));
    u.on_key(key(KeyCode::Backspace), &tx);
    u.apply(directory(request(&mut rx, "main", ""), &root), &tx);
    assert!(render(&mut u).contains("▶ profiles/"));
    u.on_key(key(KeyCode::Esc), &tx);
    assert!(render(&mut u).contains("current-preview"));
    assert!(rx.try_recv().is_err());
}

#[test]
fn tab_keeps_a_lone_file_open_when_there_is_no_other_source() {
    let (mut u, tx, mut rx) = ui();
    let mut s = snapshot("rev");
    s["items"][0]["config_sources"] = json!(["main"]);
    u.apply(Msg::Snapshot(s), &tx);
    u.on_key(key(KeyCode::Right), &tx);
    u.apply(directory(request(&mut rx, "main", ""), &["sub/", "one.ini"]), &tx);
    u.apply(file(request(&mut rx, "main", "one.ini"), "only-file"), &tx);
    u.on_key(key(KeyCode::Tab), &tx);
    let view = render(&mut u);
    assert!(view.contains("only-file") && !view.contains("Tab source") && !view.contains("Tab file"));
    assert!(rx.try_recv().is_err());
}

#[test]
fn tab_switches_sources_from_directory_direct_file_and_only_child_file() {
    let (mut u, tx, mut rx) = ui();
    u.apply(Msg::Snapshot(snapshot("rev")), &tx);
    u.on_key(key(KeyCode::Right), &tx);
    u.apply(directory(request(&mut rx, "main", ""), &["one.ini", "two.ini"]), &tx);
    u.apply(file(request(&mut rx, "main", "one.ini"), "first file"), &tx);
    u.on_key(key(KeyCode::Char('l')), &tx);
    u.on_key(key(KeyCode::Tab), &tx);
    u.apply(file(request(&mut rx, "extra", ""), "direct file"), &tx);
    assert!(render(&mut u).contains("direct file"));
    u.on_key(key(KeyCode::Tab), &tx);
    u.apply(directory(request(&mut rx, "main", ""), &["only.ini"]), &tx);
    u.apply(file(request(&mut rx, "main", "only.ini"), "only child"), &tx);
    u.on_key(key(KeyCode::Tab), &tx);
    u.apply(file(request(&mut rx, "extra", ""), "direct file"), &tx);
    u.on_key(key(KeyCode::Char('l')), &tx);
    let sources = render(&mut u);
    assert!(sources.contains("▶ extra") && sources.contains("main"), "{sources}");
    u.on_key(key(KeyCode::Up), &tx);
    assert!(render(&mut u).contains("▶ main"));
    u.on_key(key(KeyCode::Enter), &tx);
    request(&mut rx, "main", "");
    assert!(rx.try_recv().is_err());
}

#[test]
fn preview_navigation_resets_the_source_for_each_service_and_ignores_old_reads() {
    let (mut u, tx, mut rx) = ui();
    let mut s = snapshot("rev");
    s["items"][1]["config_sources"] = json!(["other"]);
    u.apply(Msg::Snapshot(s), &tx);
    u.on_key(key(KeyCode::Right), &tx);
    u.apply(directory(request(&mut rx, "main", ""), &["first.ini", "second.ini"]), &tx);
    u.apply(file(request(&mut rx, "main", "first.ini"), "from b"), &tx);
    u.on_key(key(KeyCode::Tab), &tx);
    let pending = request(&mut rx, "main", "second.ini");
    u.on_key(key(KeyCode::Down), &tx);
    u.apply(file(request_for(&mut rx, "a", "other", ""), "from a"), &tx);
    u.apply(file(pending, "late from b"), &tx);
    let view = render(&mut u);
    assert!(view.contains("config: a:other") && view.contains("from a") && !view.contains("from b"));
    u.on_key(key(KeyCode::Char('k')), &tx);
    let stale_root = request(&mut rx, "main", "");
    u.on_key(key(KeyCode::Char('j')), &tx);
    u.apply(file(request_for(&mut rx, "a", "other", ""), "current"), &tx);
    u.apply(directory(stale_root, &["ignored.ini"]), &tx);
    assert!(render(&mut u).contains("current"));
    assert!(rx.try_recv().is_err(), "a stale directory must not start an automatic file read");
    u.on_key(key(KeyCode::Up), &tx);
    u.apply(file(request(&mut rx, "main", ""), "back on b"), &tx);
    assert!(render(&mut u).contains("back on b"));
}

#[test]
fn moving_to_a_service_without_sources_returns_to_detail() {
    let (mut u, tx, mut rx) = ui();
    u.apply(Msg::Snapshot(snapshot("rev")), &tx);
    u.on_key(key(KeyCode::Right), &tx);
    u.apply(file(request(&mut rx, "main", ""), "private preview"), &tx);
    u.on_key(key(KeyCode::Char('j')), &tx);
    let view = render(&mut u);
    assert!(view.contains("detail: a") && !view.contains("private preview") && !view.contains("Config →"));
    assert!(rx.try_recv().is_err());
}

fn search(u: &mut Ui, tx: &tokio::sync::mpsc::Sender<Cmd>, query: &str) {
    u.on_key(key(KeyCode::Char('/')), tx);
    for c in query.chars() {
        assert_eq!(u.on_key(key(KeyCode::Char(c)), tx), None);
    }
    assert_eq!(u.browser.as_ref().unwrap().search_input(), Some(query));
}

#[test]
fn directory_search_selects_each_occurrence_without_altering_file_names_or_logs() {
    let (mut u, tx, mut rx) = ui();
    u.apply(Msg::Snapshot(snapshot("rev")), &tx);
    u.log_query = "log text".into();
    let context = u.context();
    u.on_key(key(KeyCode::Right), &tx);
    let name = format!("{}e\u{301}.ini", "x".repeat(150));
    let names = ["other/", "Qa?+QA?+/", "first.ini", "qa?+.ini", &name];
    u.apply(directory(request(&mut rx, "main", ""), &names), &tx);
    u.apply(file(request(&mut rx, "main", "first.ini"), "first"), &tx);
    u.on_key(key(KeyCode::Char('l')), &tx);
    search(&mut u, &tx, "\u{301}");
    assert!(render(&mut u).contains("▶…e\u{301}.ini"));
    u.on_key(key(KeyCode::Esc), &tx);
    search(&mut u, &tx, "qA?+");
    let screen = render(&mut u);
    assert!(screen.contains("[1/3]") && screen.contains("▶ Qa?+QA?+/"));
    u.on_key(key(KeyCode::Char('x')), &tx);
    assert!(render(&mut u).contains("no matches"));
    u.on_key(key(KeyCode::Backspace), &tx);
    u.on_key(key(KeyCode::Enter), &tx);
    assert!(u.browser.as_ref().unwrap().search_input().is_none());
    for (c, count, selected) in [
        ('n', "[2/3]", "▶ Qa?+QA?+/"),
        ('n', "[3/3]", "▶ qa?+.ini"),
        ('n', "[1/3]", "▶ Qa?+QA?+/"),
        ('N', "[3/3]", "▶ qa?+.ini"),
    ] {
        u.on_key(key(KeyCode::Char(c)), &tx);
        let screen = render(&mut u);
        assert!(screen.contains(count) && screen.contains(selected));
    }
    assert_eq!(u.context(), context);
    u.on_key(key(KeyCode::Enter), &tx);
    let generation = request(&mut rx, "main", "qa?+.ini");
    assert!(!u.browser.as_ref().unwrap().has_search());
    u.apply(file(generation, "inside"), &tx);
    search(&mut u, &tx, "inside");
    u.on_key(key(KeyCode::Enter), &tx);
    u.on_key(key(KeyCode::Char('R')), &tx);
    request(&mut rx, "main", "qa?+.ini");
    assert!(!u.browser.as_ref().unwrap().has_search());
    search(&mut u, &tx, "loading");
    u.on_key(key(KeyCode::Enter), &tx);
    u.on_key(key(KeyCode::Tab), &tx);
    request(&mut rx, "main", &name);
    assert!(!u.browser.as_ref().unwrap().has_search());
    assert_eq!(u.context(), context);
}

#[test]
fn file_search_reveals_and_highlights_matches_across_wrapped_rows_and_resizes() {
    use ratatui::style::Color;
    let (mut u, tx, mut rx) = ui();
    u.apply(Msg::Snapshot(snapshot("rev")), &tx);
    u.on_key(key(KeyCode::Right), &tx);
    let generation = request(&mut rx, "main", "");
    // At width 30 the border and two-digit line numbers leave 24 cells for text.
    let text = format!("{}{}AbCd aBcD\n{}ABCD", "x\n".repeat(40), "文".repeat(11), "文".repeat(500));
    u.apply(file(generation, &text), &tx);
    search(&mut u, &tx, "abcd");
    u.on_key(key(KeyCode::Enter), &tx);
    let highlighted = |u: &mut Ui, w, h, color| -> String {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal.draw(|f| u.draw_panel(f, f.area())).unwrap();
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .filter(|c| c.bg == color)
            .map(|c| c.symbol())
            .collect()
    };
    assert_eq!(highlighted(&mut u, 30, 12, Color::LightYellow), "AbCd");
    assert_eq!(highlighted(&mut u, 30, 12, Color::Blue), "aBcD");
    u.on_key(key(KeyCode::Char('N')), &tx);
    for (w, h) in [(30, 12), (60, 7), (20, 20)] {
        assert_eq!(highlighted(&mut u, w, h, Color::LightYellow), "ABCD");
    }
    u.on_key(key(KeyCode::Char('n')), &tx);
    assert_eq!(highlighted(&mut u, 20, 20, Color::LightYellow), "AbCd");
    u.on_key(key(KeyCode::Esc), &tx);
    assert!(!u.browser.as_ref().unwrap().has_search());
    assert!(highlighted(&mut u, 20, 20, Color::LightYellow).is_empty());
    search(&mut u, &tx, "other");
    u.on_key(key(KeyCode::Esc), &tx);
    assert!(!u.browser.as_ref().unwrap().has_search());
    u.on_key(key(KeyCode::Esc), &tx);
    assert!(u.browser.is_none());
}

#[test]
fn config_browser_discards_stale_replies_and_clears_content_on_reload_or_disconnect() {
    let (mut u, tx, mut rx) = ui();
    u.apply(Msg::Snapshot(snapshot("rev")), &tx);
    u.on_key(key(KeyCode::Right), &tx);
    let old = request(&mut rx, "main", "");
    u.on_key(key(KeyCode::Tab), &tx);
    let current = request(&mut rx, "extra", "");
    u.apply(file(current, "new-preview"), &tx);
    u.apply(file(old, "stale-preview"), &tx);
    let frame = render(&mut u);
    assert!(frame.contains("/conf/very-long-configuration-directory ") && !frame.contains("very-long-configuration-directory/"));
    assert!(frame.contains("config: b:extra 2/2") && frame.contains("new-preview") && !frame.contains("stale-preview"));
    u.on_key(key(KeyCode::Char('R')), &tx);
    let retry = request(&mut rx, "extra", "");
    u.apply(
        Msg::ConfigFile {
            generation: retry,
            result: Err("permission denied".into()),
        },
        &tx,
    );
    let frame = render(&mut u);
    assert!(frame.contains("permission denied") && !frame.contains("new-preview"));
    u.on_key(key(KeyCode::Esc), &tx);
    u.on_key(key(KeyCode::Right), &tx);
    let reopened = request(&mut rx, "main", "");
    u.apply(file(retry, "old-preview"), &tx);
    assert!(!render(&mut u).contains("old-preview"));
    u.apply(file(reopened, "temporary"), &tx);
    u.apply(Msg::Snapshot(snapshot("rev")), &tx);
    assert!(render(&mut u).contains("temporary"));
    u.apply(Msg::Disconnected("lost".into()), &tx);
    assert!(!render(&mut u).contains("temporary"));
    u.on_key(key(KeyCode::Right), &tx);
    assert!(render(&mut u).contains("← Logs  Detail →"));
    assert_eq!(u.panel, Panel::Detail);
    assert!(rx.try_recv().is_err());
    u.apply(Msg::Snapshot(snapshot("rev")), &tx);
    u.on_key(key(KeyCode::Right), &tx);
    let generation = request(&mut rx, "main", "");
    u.apply(Msg::Snapshot(snapshot("next")), &tx);
    u.apply(file(generation, "late-preview"), &tx);
    assert!(u.browser.is_none());
    assert!(!render(&mut u).contains("late-preview"));
}

#[test]
fn preview_handles_control_characters_wrapping_and_scrolling_beyond_u16() {
    let (mut u, tx, mut rx) = ui();
    u.apply(Msg::Snapshot(snapshot("rev")), &tx);
    u.on_key(key(KeyCode::Right), &tx);
    let generation = request(&mut rx, "main", "");
    let text = format!("header\t= \\t\r\n\x1b[2J\n{}line-end\n{}last-line", "中文".repeat(64), "\n".repeat(70000));
    u.apply(file(generation, &text), &tx);
    let frame = render(&mut u);
    assert!(frame.contains("[truncated]") && frame.contains("header    = \\t") && frame.contains("line-end"));
    assert!(frame.contains("\\u{1b}[2J") && !frame.contains('\x1b'));
    assert!(!frame.contains("last-line"));
    u.on_key(key(KeyCode::PageDown), &tx);
    assert!(!render(&mut u).contains("header"));
    u.on_key(key(KeyCode::PageUp), &tx);
    assert!(render(&mut u).contains("header"));
    assert!(rx.try_recv().is_err());
    u.on_key(key(KeyCode::End), &tx);
    assert!(render(&mut u).contains("last-line"));
    u.on_key(key(KeyCode::Home), &tx);
    for (w, h) in [(1, 1), (8, 4), (32, 10), (80, 24)] {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal.draw(|f| u.draw(f)).unwrap();
    }
    assert!(render(&mut u).contains("header"));
}

#[test]
fn opening_list_before_root_reply_waits_for_names_and_keeps_service_focus_isolated() {
    let (mut u, tx, mut rx) = ui();
    u.apply(Msg::Snapshot(snapshot("rev")), &tx);
    u.on_key(key(KeyCode::Right), &tx);
    let root = request(&mut rx, "main", "");
    u.on_key(key(KeyCode::Char('l')), &tx);
    u.on_key(key(KeyCode::Down), &tx);
    assert_eq!(u.selected.as_deref(), Some("b"));
    u.apply(directory(root, &["one.ini", "two.ini"]), &tx);
    assert!(render(&mut u).contains("▶ one.ini"));
    assert!(rx.try_recv().is_err());
    u.on_key(key(KeyCode::Esc), &tx);
    u.apply(file(request(&mut rx, "main", "one.ini"), "restored-file"), &tx);
    assert!(render(&mut u).contains("restored-file"));
}

#[test]
fn cancelling_a_queued_list_preserves_the_preview_query() {
    let (mut u, tx, mut rx) = ui();
    u.apply(Msg::Snapshot(snapshot("rev")), &tx);
    u.on_key(key(KeyCode::Right), &tx);
    let root = request(&mut rx, "main", "");
    search(&mut u, &tx, "needle");
    u.on_key(key(KeyCode::Enter), &tx);
    u.on_key(key(KeyCode::Char('l')), &tx);
    u.on_key(key(KeyCode::Esc), &tx);
    u.apply(directory(root, &["file.ini", "other.ini"]), &tx);
    u.apply(file(request(&mut rx, "main", "file.ini"), "key=needle"), &tx);
    let view = render(&mut u);
    assert!(view.contains("[1/1]") && view.contains("key=needle") && !view.contains("other.ini"));
}

#[test]
fn cancelling_a_pending_directory_restores_the_search_and_drops_late_entries() {
    let (mut u, tx, mut rx) = ui();
    u.apply(Msg::Snapshot(snapshot("rev")), &tx);
    u.on_key(key(KeyCode::Right), &tx);
    u.apply(directory(request(&mut rx, "main", ""), &["nested/", "first.ini"]), &tx);
    u.apply(file(request(&mut rx, "main", "first.ini"), "word word"), &tx);
    search(&mut u, &tx, "word");
    u.on_key(key(KeyCode::Enter), &tx);
    u.on_key(key(KeyCode::Char('n')), &tx);
    let original = render(&mut u);
    assert!(original.contains("[2/2]"));
    u.on_key(key(KeyCode::Char('l')), &tx);
    u.on_key(key(KeyCode::Up), &tx);
    u.on_key(key(KeyCode::Enter), &tx);
    let pending = request(&mut rx, "main", "nested");
    u.on_key(key(KeyCode::Esc), &tx);
    u.apply(directory(pending, &["stale.ini"]), &tx);
    let view = render(&mut u);
    assert!(view.contains("[2/2]") && view.contains("word word") && !view.contains("stale.ini"));
    assert!(rx.try_recv().is_err());
}
