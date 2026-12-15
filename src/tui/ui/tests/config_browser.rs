use super::*;
use ratatui::{Terminal, backend::TestBackend};

fn snapshot(revision: &str) -> Value {
    let mut s = state(&["b", "a"]);
    s["config_revision"] = json!(revision);
    s["items"][0]["config_sources"] = json!(["main", "extra"]);
    s
}

fn request(rx: &mut tokio::sync::mpsc::Receiver<Cmd>, expected_source: &str, expected_path: &str) -> u64 {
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
    assert_eq!(service, "b");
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

#[test]
fn arrows_move_between_detail_logs_and_config_without_wrapping() {
    let (mut u, tx, mut rx) = ui();
    u.apply(Msg::Snapshot(snapshot("rev")), &tx);
    let view = render(&mut u);
    assert!(view.contains("← Detail  Logs  Config →") && view.contains("log: svc:b"));
    u.on_key(key(KeyCode::Left), &tx);
    u.on_key(key(KeyCode::Left), &tx);
    u.on_key(key(KeyCode::Char('c')), &tx);
    assert!(render(&mut u).contains("detail: b"));
    u.on_key(key(KeyCode::Right), &tx);
    assert!(render(&mut u).contains("log: svc:b"));
    assert!(rx.try_recv().is_err());

    u.on_key(key(KeyCode::Right), &tx);
    let first = request(&mut rx, "main", "");
    u.on_key(key(KeyCode::Right), &tx);
    u.on_key(key(KeyCode::Char('c')), &tx);
    assert!(render(&mut u).contains("config: b:main"));
    assert_eq!(u.context()["panel"], "logs");
    assert!(rx.try_recv().is_err());

    u.on_key(key(KeyCode::Left), &tx);
    assert!(render(&mut u).contains("log: svc:b"));
    u.on_key(key(KeyCode::Right), &tx);
    let second = request(&mut rx, "main", "");
    u.apply(file(first, "stale-preview"), &tx);
    assert!(!render(&mut u).contains("stale-preview"));
    u.apply(file(second, "current-preview"), &tx);
    assert!(render(&mut u).contains("current-preview"));
    u.on_key(key(KeyCode::Left), &tx);
    assert!(render(&mut u).contains("log: svc:b"));
    assert!(u.notices.is_empty());
    assert!(rx.try_recv().is_err());
}

#[test]
fn config_browser_preserves_service_targets_and_background_logs() {
    let (mut u, tx, mut rx) = ui();
    u.apply(Msg::Snapshot(snapshot("rev")), &tx);
    u.marked.insert("a".into());
    u.log_query = "while browsing".into();
    u.log_wrap = true;
    let context = u.context();
    u.on_key(key(KeyCode::Right), &tx);
    let generation = request(&mut rx, "main", "");
    let listing = json!({"kind":"directory", "root":"/conf", "entries":[
        {"directory":true, "name":"app"},
        {"directory":false, "name":"secret name.ini"}
    ]});
    u.apply(
        Msg::ConfigFile {
            generation,
            result: Ok(listing.clone()),
        },
        &tx,
    );
    assert!(render(&mut u).contains("▶ app/"));
    u.on_key(key(KeyCode::Down), &tx);
    assert!(render(&mut u).contains("▶ secret name.ini"));
    u.on_key(key(KeyCode::Enter), &tx);
    let generation = request(&mut rx, "main", "secret name.ini");
    u.apply(file(generation, "key=private"), &tx);
    assert!(render(&mut u).contains("key=private"));
    u.apply(
        Msg::Log {
            generation: u.log_generation,
            frame: json!({"type":"record","record":{"text":"while browsing"}}),
        },
        &tx,
    );
    for c in ['f', 'w', 'C', 's', 'r', 'x', 'L', 'p', 'X', ' ', 'm'] {
        u.on_key(key(KeyCode::Char(c)), &tx);
    }
    assert_eq!(u.context(), context);
    assert!(rx.try_recv().is_err());
    u.on_key(key(KeyCode::Backspace), &tx);
    let generation = request(&mut rx, "main", "");
    u.apply(
        Msg::ConfigFile {
            generation,
            result: Ok(listing),
        },
        &tx,
    );
    assert!(render(&mut u).contains("▶ secret name.ini"));
    u.on_key(key(KeyCode::Esc), &tx);
    assert!(u.browser.is_none());
    assert!(render(&mut u).contains("while browsing"));
    assert!(u.log_wrap);
    assert_eq!(u.targets(), ["a"]);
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
    let generation = request(&mut rx, "main", "");
    search(&mut u, &tx, "qA?+");
    u.apply(
        Msg::ConfigFile {
            generation,
            result: Ok(json!({"kind":"directory", "entries":[
                {"directory":true, "name":"other"},
                {"directory":true, "name":"Qa?+QA?+"},
                {"directory":false, "name":"qa?+.ini"}
            ]})),
        },
        &tx,
    );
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
    let generation = request(&mut rx, "extra", "");
    assert!(!u.browser.as_ref().unwrap().has_search());
    let name = format!("{}e\u{301}.ini", "x".repeat(150));
    u.apply(
        Msg::ConfigFile {
            generation,
            result: Ok(json!({"kind":"directory", "entries":[{"directory":false, "name":name}]})),
        },
        &tx,
    );
    search(&mut u, &tx, "\u{301}");
    assert!(render(&mut u).contains("▶…e\u{301}.ini"));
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
    assert!(render(&mut u).contains("← Detail  Logs →"));
    assert_eq!(u.panel, Panel::Logs);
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
    u.on_key(key(KeyCode::End), &tx);
    assert!(render(&mut u).contains("last-line"));
    u.on_key(key(KeyCode::Home), &tx);
    for (w, h) in [(1, 1), (8, 4), (32, 10), (80, 24)] {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal.draw(|f| u.draw(f)).unwrap();
    }
    assert!(render(&mut u).contains("header"));
}
