//! Layout and interaction regressions at real terminal sizes.
use super::*;
use ratatui::{Terminal, backend::TestBackend, buffer::Buffer};
mod groups;

fn frame(u: &mut Ui, width: u16, height: u16) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|f| u.draw(f)).unwrap();
    terminal.backend().buffer().clone()
}

fn lines(buffer: &Buffer) -> Vec<String> {
    (0..buffer.area.height)
        .map(|y| (0..buffer.area.width).map(|x| buffer[(x, y)].symbol()).collect())
        .collect()
}

fn populated(u: &mut Ui) {
    u.snap["project_id"] = json!("demo");
    u.snap["manager_status"] = json!("serving");
    u.snap["manager_run_id"] = json!("run-0123456789abcdef0123");
    u.snap["launch_mode"] = json!("foreground");
    u.session["session_id"] = json!("fs-0123456789abcdef0123");
    let now = crate::util::now_ms();
    u.session["idle_deadline_ms"] = json!(now + 1_800_000);
    u.session["max_deadline_ms"] = json!(now + 86_400_000);
    for (i, s) in u.snap["items"].as_array_mut().unwrap().iter_mut().enumerate() {
        s["instance"] = json!({"pid":4242 + i});
        s["process"] = json!({"cpu_percent":12.5, "rss_bytes":134217728, "uptime_ms":90061000});
        s["hang"] = json!({"status":"pass", "confirmed_hung":false});
        s["desired_state"] = json!("running");
        s["recovery"] = json!({"state":"allowed"});
    }
    u.log_lines.push_back("business-log-message".into());
}

#[test]
fn global_header_uses_all_included_services_and_keeps_notices_off_the_panel_keys() {
    let (mut u, tx, _) = ui();
    u.on_key(key(KeyCode::Left), &tx);
    populated(&mut u);
    u.snap["items"][1]["observed_liveness"] = json!("absent");
    u.snap["items"].as_array_mut().unwrap().push(json!({"service_id":"other","included":false}));
    u.snap["active_operations"] = json!([{"operation_id":"op-2"}]);
    u.service_query = "alive".into();
    let rows = lines(&frame(&mut u, 80, 24));
    assert!(rows[0].starts_with('┌') && rows[0].ends_with('┐'));
    for key in ["↑↓ select", "Enter detail", "m menu", "Space mark", "g filter", "S sort"] {
        assert!(rows[0].contains(key), "missing {key}: {}", rows[0]);
    }
    assert!(rows[1].contains("project demo") && rows[1].contains("serving") && rows[1].contains("control") && rows[1].contains("foreground"));
    assert!(rows[2].contains("run-0123456789abcdef0123") && rows[2].contains("alive 1/2") && rows[2].contains("active ops 1"));
    assert!(rows[3].contains("fs-0123456789abcdef0123") && rows[3].contains("idle") && rows[3].contains("lifetime"));
    assert!(rows[4].starts_with('└') && rows[4].contains("? help") && rows[4].contains("Q end session") && rows[4].ends_with('┘'));
    assert!(rows[5].contains("services (1/3)"));
    assert!(rows[23].contains("Tab source") && rows[23].contains("/ find") && !rows[23].contains("select"));
    u.notice("restart: success".into());
    let updated = lines(&frame(&mut u, 80, 24));
    assert!(updated[4].contains("restart: success"));
    assert_eq!(updated[0], rows[0]);
    assert_eq!(updated[23], rows[23]);
}

#[test]
fn global_header_prioritizes_connection_state_and_stops_advertising_writes() {
    let (mut u, tx, _) = ui();
    populated(&mut u);
    u.snap["project_id"] = json!("long-project-name".repeat(10));
    let rows = lines(&frame(&mut u, 132, 36));
    assert!(rows[0].contains("s start") && rows[0].contains("x stop") && rows[0].contains("r restart") && rows[0].contains("L reload"));
    assert!(rows[1].contains('…') && rows[1].contains("serving"));
    u.read_only = true;
    let rows = lines(&frame(&mut u, 132, 36));
    assert!(rows[1].contains("READ-ONLY") && !rows[0].contains("s start"));
    u.read_only = false;
    u.apply(Msg::Disconnected("connection lost".into()), &tx);
    for width in [48, 80, 132] {
        let rows = lines(&frame(&mut u, width, 24));
        assert!(rows[1].contains("STALE") && !rows[1].contains("serving"));
        assert!(rows[2].contains("connection lost") && !rows[2].contains("alive"));
        assert!(!rows[0].contains("s start"));
    }
}

#[test]
fn bottom_keys_follow_log_controls_config_directory_preview_and_detail() {
    let (mut u, tx, _rx) = ui();
    assert!(lines(&frame(&mut u, 80, 24))[23].contains("← logs"));
    u.snap["items"][0]["config_sources"] = json!(["main", "extra"]);
    let detail = lines(&frame(&mut u, 132, 36));
    assert!(detail.iter().any(|line| line.contains("← Logs  Detail  Config →")));
    assert!(detail[35].contains("←→ panel") && detail[35].contains("PgUp/PgDn scroll"));
    assert!(!detail[35].contains("Tab source") && !detail[35].contains("Enter detail"));
    u.on_key(key(KeyCode::Left), &tx);
    for c in ['f', 'w'] {
        u.on_key(key(KeyCode::Char(c)), &tx);
    }
    let logs = lines(&frame(&mut u, 132, 36));
    assert_eq!(logs[0], detail[0]);
    assert!(logs[35].contains("→ detail") && logs[35].contains("l list") && logs[35].contains("w unwrap") && logs[35].contains("f follow"));
    u.on_key(key(KeyCode::Right), &tx);
    assert_eq!(lines(&frame(&mut u, 132, 36))[35], detail[35]);
    u.on_key(key(KeyCode::Right), &tx);
    let generation = u.browse_generation;
    u.apply(
        Msg::ConfigFile {
            generation,
            result: Ok(json!({"kind":"directory","entries":[
                {"name":"a","directory":false}, {"name":"b","directory":false}
            ]})),
        },
        &tx,
    );
    u.apply(
        Msg::ConfigFile {
            generation: u.browse_generation,
            result: Ok(json!({"kind":"file","text":"contents"})),
        },
        &tx,
    );
    let preview = lines(&frame(&mut u, 80, 24));
    assert!(preview[0].contains("↑↓ select") && !preview[0].contains("Enter detail"));
    for hint in ["← detail", "l list", "Tab file", "PgUp/PgDn page"] {
        assert!(preview[23].contains(hint), "missing {hint}: {}", preview[23]);
    }
    u.on_key(key(KeyCode::Char('l')), &tx);
    let directory = lines(&frame(&mut u, 80, 24));
    assert!(!directory[0].contains("↑↓ select"));
    for hint in ["↑↓ select", "Enter open", "Tab source", "Esc/l cancel"] {
        assert!(directory[23].contains(hint), "missing {hint}: {}", directory[23]);
    }
    u.on_key(key(KeyCode::Esc), &tx);
    assert_eq!(lines(&frame(&mut u, 80, 24))[23], preview[23]);
    u.on_key(key(KeyCode::Left), &tx);
    assert_eq!(lines(&frame(&mut u, 132, 36))[35], detail[35]);
    u.on_key(key(KeyCode::Left), &tx);
    assert_eq!(lines(&frame(&mut u, 132, 36))[35], logs[35]);
    u.focus = Focus::Tool;
    let tool = lines(&frame(&mut u, 80, 24));
    assert!(tool[2].contains("tool") && tool[23].contains("Ctrl-A Esc") && !tool[0].contains("↑↓ select"));
}

#[test]
fn search_prompt_owns_the_footer_and_search_keys_are_local_to_the_panel() {
    let (mut u, tx, mut rx) = ui();
    u.on_key(key(KeyCode::Left), &tx);
    u.log_lines.push_back("first search".into());
    u.log_lines.push_back("second search".into());
    u.snap["items"][0]["config_sources"] = json!(["main"]);
    for pattern in ["first", "second"] {
        for c in format!("/{pattern}").chars() {
            u.on_key(key(KeyCode::Char(c)), &tx);
        }
        let rows = lines(&frame(&mut u, 80, 24));
        assert!(rows[23].contains(&format!("/{pattern}")) && rows[23].contains("Enter apply"));
        u.on_key(key(KeyCode::Enter), &tx);
        assert!(lines(&frame(&mut u, 80, 24))[23].contains("n/N next/prev"));
        assert_eq!(u.log_query, pattern);
    }
    u.on_key(key(KeyCode::Right), &tx);
    assert!(render(&mut u).contains("detail: b"));
    assert!(rx.try_recv().is_err());
    u.on_key(key(KeyCode::Right), &tx);
    assert!(matches!(rx.try_recv(), Ok(Cmd::Browse { .. })));
    u.apply(
        Msg::ConfigFile {
            generation: u.browse_generation,
            result: Ok(json!({"kind":"file","text":"qQ?+rnNA"})),
        },
        &tx,
    );
    for c in "/qQ?+rnNA".chars() {
        assert_eq!(u.on_key(key(KeyCode::Char(c)), &tx), None);
    }
    let rows = lines(&frame(&mut u, 80, 24));
    assert!(rows[23].contains("/qQ?+rnNA") && !rows[4].contains("q detach"));
    assert!(!u.context().to_string().contains("qQ?+rnNA"));
    u.on_key(key(KeyCode::Enter), &tx);
    assert!(lines(&frame(&mut u, 80, 24))[23].contains("n/N next/prev"));
    assert_eq!(u.log_query, "second");
    assert!(rx.try_recv().is_err());
}

#[test]
fn service_filter_and_task_validation_leave_their_active_prompts_visible() {
    let (mut u, tx, _rx) = ui();
    u.on_key(key(KeyCode::Left), &tx);
    u.on_key(key(KeyCode::Char('g')), &tx);
    u.on_key(key(KeyCode::Char('b')), &tx);
    let rows = lines(&frame(&mut u, 80, 24));
    assert!(rows[0].contains("Enter apply") && rows[0].contains("Esc clear"));
    assert!(rows[5].contains("services (@group, tag, name, state): b"));
    assert!(!rows[23].contains("w wrap"));
    u.on_key(key(KeyCode::Esc), &tx);
    u.config = json!({"actions":{"maintenance":{"params":{"a":{"required":true},"b":{},"c":{},"d":{},"e":{}}}}});
    u.on_key(key(KeyCode::Char('a')), &tx);
    u.on_key(key(KeyCode::Enter), &tx);
    for _ in 0..5 {
        u.on_key(key(KeyCode::Enter), &tx);
    }
    assert_eq!(u.focus, Focus::TaskForm);
    for height in [12, 24] {
        let rows = lines(&frame(&mut u, 80, height));
        assert!(rows.last().unwrap().contains("a is required"), "{rows:?}");
    }
}

#[test]
fn full_width_table_sits_above_logs_and_shows_process_metrics() {
    for (width, height) in [(80, 24), (132, 36)] {
        let (mut u, tx, _) = ui();
        u.on_key(key(KeyCode::Left), &tx);
        populated(&mut u);
        let rows = lines(&frame(&mut u, width, height));
        println!("TUI preview ({width}x{height}):\n{}", rows.join("\n"));
        let header = rows.iter().position(|row| row.contains("NAME")).unwrap();
        let log = rows.iter().position(|row| row.contains("log: svc:b:actions")).unwrap();
        assert!(header < log);
        for label in ["NAME", "STATE", "PID", "CPU%", "MEM", "UPTIME", "CHECK"] {
            assert!(rows[header].contains(label), "missing {label}: {}", rows[header]);
        }
        let service = rows.iter().find(|row| row.contains("4242")).unwrap();
        for value in ["alive", "12.5%", "128.0 MiB", "1d 01:01", "ok"] {
            assert!(service.contains(value), "missing {value}: {service}");
        }
        assert!(rows[log + 1].contains("business-log-message"));
        assert_eq!(rows[header].chars().next(), Some('│'));
        assert_eq!(rows[header].chars().last(), Some('│'));
        assert_eq!(rows[log].chars().next(), Some('┌'));
        assert_eq!(rows[log].chars().last(), Some('┐'));
        assert!(!rows.iter().any(|row| row.contains("detail:")));
        if width == 132 {
            for label in ["INTENT", "RECOVERY", "OPERATION"] {
                assert!(rows[header].contains(label), "missing {label}: {}", rows[header]);
            }
        }
    }
}

#[test]
fn absent_metrics_use_placeholders_and_stale_observations_are_visible() {
    let (mut u, _, _) = ui();
    populated(&mut u);
    u.snap["items"][0]["process"] = Value::Null;
    u.snap["items"][0]["observation_fresh"] = json!(false);
    let buffer = frame(&mut u, 80, 24);
    let rows = lines(&buffer);
    let header = rows.iter().find(|row| row.contains("CPU%")).unwrap();
    let row = rows.iter().find(|row| row.contains("4242")).unwrap();
    for column in ["CPU%", "MEM", "UPTIME"] {
        let start = header[..header.find(column).unwrap()].chars().count();
        assert_eq!(row.chars().nth(start), Some('-'), "{column} must be unknown: {row}");
    }
    assert!(row.contains("alive*"), "{row}");
    assert!(rows.iter().any(|row| row.contains("* stale observation")));
    u.snap["items"][0]["process"] = json!({"cpu_percent":0.0, "rss_bytes":0, "uptime_ms":0});
    let rows = lines(&frame(&mut u, 80, 24));
    let row = rows.iter().find(|row| row.contains("4242")).unwrap();
    assert!(row.contains("0.0%") && row.contains("0.0 MiB") && row.contains("00:00:00"), "{row}");
}

#[test]
fn detail_panel_and_popup_show_the_selected_process_window() {
    let (mut u, tx, _) = ui();
    u.on_key(key(KeyCode::Left), &tx);
    populated(&mut u);
    let process = &mut u.snap["items"][0]["process"];
    process["window"] = json!({
        "window_secs": 600, "samples": 4, "span_ms": 30000,
        "cpu_avg_percent": 39.6, "cpu_min_percent": 0.0, "cpu_peak_percent": 200.0,
        "rss_avg_bytes": 134217728, "rss_min_bytes": 75497472, "rss_peak_bytes": 201326592, "rss_change_bytes": 8388608
    });
    process["day"] = json!({
        "window_secs": 86400, "samples": 17280, "span_ms": 86395000,
        "cpu_avg_percent": 14.1, "cpu_min_percent": 0.0, "cpu_peak_percent": 262.0,
        "rss_avg_bytes": 125829120, "rss_min_bytes": 67108864, "rss_peak_bytes": 268435456, "rss_change_bytes": -8388608
    });
    process["points"] = json!([
        {"offset_ms": 0, "cpu_percent": null, "rss_bytes": 125829120},
        {"offset_ms": 5000, "cpu_percent": 200.0, "rss_bytes": 201326592},
        {"offset_ms": 15000, "cpu_percent": 0.0, "rss_bytes": 75497472},
        {"offset_ms": 30000, "cpu_percent": 12.5, "rss_bytes": 134217728}
    ]);
    for action in [KeyCode::Char('v'), KeyCode::Enter] {
        u.on_key(key(action), &tx);
        let rows = lines(&frame(&mut u, 80, 24));
        println!("Detail (80x24):\n{}", rows.join("\n"));
        assert!(rows.iter().any(|row| row.contains("CPU avg 39.6%")));
        // On a 24-row terminal the inline chart now continues below the fold.
        // Verify its labels are reachable without opening the popup or hiding the table.
        let rows = if u.focus == Focus::List {
            u.on_key(key(KeyCode::PageDown), &tx);
            let scrolled = lines(&frame(&mut u, 80, 24));
            assert!(scrolled.iter().any(|row| row.contains("-30s") && row.contains("latest")));
            u.on_key(key(KeyCode::Home), &tx);
            lines(&frame(&mut u, 80, 27))
        } else {
            rows
        };
        for expected in [
            "CPU 12.5%  RSS 128.0 MiB  uptime 90061s",
            "Last 10m  ·  4 samples over 30s",
            "CPU avg 39.6%  min 0.0%  max 200.0%",
            "RSS avg 128.0 MiB  min 72.0 MiB  max 192.0 MiB  change +8.0 MiB",
            "Last 24h  ·  17280 samples over 23h59m55s",
            "CPU avg 14.1%  min 0.0%  max 262.0%",
            "RSS avg 120.0 MiB  min 64.0 MiB  max 256.0 MiB  change -8.0 MiB",
            "-30s",
            "latest",
        ] {
            assert!(rows.iter().any(|row| row.contains(expected)), "missing {expected}: {rows:#?}");
        }
        assert!(rows.iter().any(|r| r.contains("CPU % · 10m") && r.contains("RSS MiB · 10m")));
        assert!(!rows.iter().any(|r| r.contains("· 24h")));
        // Each valid sample contributes one dot. A null CPU value leaves no trace.
        let dots = rows.iter().flat_map(|row| row.chars()).filter(|ch| ('⠁'..='⣿').contains(ch));
        assert_eq!(dots.map(|ch| (ch as u32 - 0x2800).count_ones()).sum::<u32>(), 7);
        let narrow = lines(&frame(&mut u, 44, 36));
        let cpu = narrow.iter().position(|r| r.contains("CPU % · 10m")).unwrap();
        let rss = narrow.iter().position(|r| r.contains("RSS MiB · 10m")).unwrap();
        assert!(cpu < rss, "{narrow:#?}");
        u.on_key(key(KeyCode::Esc), &tx);
    }

    // A snapshot from an older manager has current metrics only.
    u.on_key(key(KeyCode::Char('v')), &tx);
    u.on_key(key(KeyCode::Down), &tx);
    let text = render(&mut u);
    assert!(text.contains("detail: a") && text.contains("RSS 128.0 MiB") && !text.contains("CPU avg"));
    u.snap["items"][1]["process"] = Value::Null;
    let text = render(&mut u);
    assert!(text.contains("CPU -  RSS -  uptime -") && !text.contains("Last 10m"));
}

#[test]
fn cached_process_readings_expire_in_the_table_and_detail_until_refresh() {
    let (mut u, tx, _) = ui();
    populated(&mut u);
    u.snap["items"][0]["process"]["sample_interval_secs"] = json!(5);
    u.snap["items"][0]["process"]["window"] = json!({"window_secs": 600, "samples": 2, "span_ms": 5000});
    u.snap["items"][1]["process"] = Value::Null;
    let mut snapshot = u.snap.clone();
    u.snap["items"][0]["process"]["sampled_at_ms"] = json!(crate::util::now_ms() - 16000);
    let expired = render(&mut u);
    assert!(!expired.contains("Last 10m") && !expired.contains("12.5%"));

    snapshot["items"][0]["process"]["sampled_at_ms"] = json!(crate::util::now_ms() - 6000);
    u.apply(Msg::Snapshot(snapshot.clone()), &tx);
    assert!(render(&mut u).contains("Last 10m"));
    u.apply(Msg::Disconnected("test".into()), &tx);
    let disconnected = render(&mut u);
    assert!(!disconnected.contains("Last 10m") && !disconnected.contains("12.5%"));
    u.apply(Msg::Snapshot(snapshot), &tx);
    assert!(render(&mut u).contains("Last 10m"));
}

#[test]
fn detail_distinguishes_a_first_sample_from_zero_cpu_and_small_rss_changes() {
    let (mut u, _, _) = ui();
    u.snap["items"][0]["process"] = json!({
        "cpu_percent": null, "rss_bytes": 1048576,
        "window": {
            "window_secs": 300, "samples": 1, "span_ms": 0,
            "cpu_avg_percent": null, "cpu_peak_percent": null,
            "rss_avg_bytes": 1048576, "rss_peak_bytes": 1048576, "rss_change_bytes": null
        }
    });
    let text = render(&mut u);
    assert!(text.contains("Last 5m") && !text.contains("Last 24h") && !text.contains("CPU % ·"));
    assert!(text.contains("1 sample over 0s") && text.contains("CPU avg -  min -  max -"));
    assert!(text.contains("RSS avg 1.0 MiB  min -  max 1.0 MiB  change -"));

    let window = &mut u.snap["items"][0]["process"]["window"];
    window["samples"] = json!(2);
    window["span_ms"] = json!(1010);
    window["cpu_avg_percent"] = json!(0.0);
    window["cpu_peak_percent"] = json!(0.0);
    window["rss_change_bytes"] = json!(-4096);
    let rows = lines(&frame(&mut u, 40, 24));
    assert!(rows.iter().any(|row| row.contains("CPU avg 0.0%  min -  max 0.0%")));
    assert!(rows.iter().any(|row| row.contains("-4.0 KiB")), "{rows:#?}");

    // A manager without sample_interval_secs still samples every second.
    u.snap["items"][0]["process"]["sampled_at_ms"] = json!(crate::util::now_ms() - 4000);
    assert!(!render(&mut u).contains("Last 5m"));
}

#[test]
fn table_scrolls_selected_service_into_view_and_keeps_identity_on_resize_and_reorder() {
    let (mut u, tx, _) = ui();
    u.on_key(key(KeyCode::Left), &tx);
    let ids: Vec<_> = (0..26).map(|i| format!("service-{i:02}")).collect();
    u.selected = None;
    u.selection_initialized = false;
    u.apply(Msg::Snapshot(state(&ids.iter().map(String::as_str).collect::<Vec<_>>())), &tx);
    for _ in 0..25 {
        u.on_key(key(KeyCode::Down), &tx);
    }
    for (width, height) in [(132, 36), (80, 24), (48, 12)] {
        let rows = lines(&frame(&mut u, width, height));
        let log_row = rows.iter().position(|row| row.contains("log:")).unwrap();
        assert!(rows[..log_row].iter().any(|row| row.contains("▶") && row.contains("service-25")), "{rows:#?}");
        assert!(u.table_state.offset() > 0);
        assert_eq!(u.selected.as_deref(), Some("service-25"));
        assert_eq!(u.current_source(), "svc:service-25:actions");
    }
    let reversed: Vec<_> = ids.iter().rev().map(String::as_str).collect();
    u.apply(Msg::Snapshot(state(&reversed)), &tx);
    let rows = lines(&frame(&mut u, 80, 24));
    assert!(rows.iter().any(|row| row.contains("▶") && row.contains("service-25")));
    assert_eq!(u.table_state.selected(), Some(0));
}

#[test]
fn detail_popup_scrolls_all_information_and_never_sends_service_control_keys() {
    let (mut u, tx, mut rx) = ui();
    u.on_key(key(KeyCode::Left), &tx);
    u.snap["items"][0]["blockers"] = json!((0..60).map(|i| format!("reason-{i:02}")).collect::<Vec<_>>());
    u.marked.insert("a".into());
    u.log_source_idx = 1;
    let source = u.current_source();
    u.on_key(key(KeyCode::Enter), &tx);
    assert_eq!(u.focus, Focus::Detail);
    assert!(render(&mut u).contains("detail: b"));
    for control in ['r', 's', 'x', 'p', 'X'] {
        u.on_key(key(KeyCode::Char(control)), &tx);
    }
    assert!(rx.try_recv().is_err(), "popup input must not control a service");
    u.on_key(key(KeyCode::End), &tx);
    let rows = lines(&frame(&mut u, 48, 12));
    assert!(rows.iter().any(|row| row.contains("reason-59")), "{rows:#?}");
    u.on_key(key(KeyCode::Home), &tx);
    assert!(render(&mut u).contains("b ()  mode"));
    u.on_key(key(KeyCode::Esc), &tx);
    assert_eq!(u.focus, Focus::List);
    assert_eq!(u.selected.as_deref(), Some("b"));
    assert_eq!(u.targets(), ["a"]);
    assert_eq!(u.current_source(), source);
    assert!(!render(&mut u).contains("detail: b"));
    u.on_key(key(KeyCode::Char('?')), &tx);
    u.on_key(key(KeyCode::End), &tx);
    let rows = lines(&frame(&mut u, 80, 24));
    assert!(rows.iter().any(|row| row.contains("Tool view:")), "{rows:#?}");
}

#[test]
fn operation_updates_refresh_an_open_popup_without_stealing_other_views() {
    let (mut u, tx, _) = ui();
    u.on_key(key(KeyCode::Char('d')), &tx);
    for phase in ["running", "terminal"] {
        let operation = json!({"operation_id":"op-42", "action":"restart", "phase":phase, "outcome":"success"});
        u.apply(Msg::Operation(operation), &tx);
        assert_eq!(u.focus, Focus::Detail);
    }
    u.on_key(key(KeyCode::Char('o')), &tx);
    assert!(render(&mut u).contains("op-42 restart"));
    u.on_key(key(KeyCode::Char('o')), &tx);
    assert_eq!(u.focus, Focus::List);
    assert!(!render(&mut u).contains("operations / last result"));
}

#[test]
fn zoom_gives_height_to_logs_and_esc_restores_the_two_panes() {
    let (mut u, tx, _) = ui();
    u.on_key(key(KeyCode::Left), &tx);
    populated(&mut u);
    for _ in 0..3 {
        u.on_key(key(KeyCode::Char('+')), &tx);
    }
    let rows = lines(&frame(&mut u, 80, 24));
    assert!(rows[2].contains("log:"));
    assert!(!rows.iter().any(|row| row.contains("NAME")));
    u.on_key(key(KeyCode::Esc), &tx);
    let rows = lines(&frame(&mut u, 80, 24));
    assert!(rows[5].contains("services"));
    assert_eq!(u.selected.as_deref(), Some("b"));
    assert_eq!(u.current_source(), "svc:b:actions");
}

#[test]
fn narrow_and_tiny_terminals_can_render_both_empty_and_populated_views() {
    let (mut u, tx, _) = ui();
    populated(&mut u);
    for (width, height) in [(1, 1), (8, 4), (32, 10), (50, 16)] {
        for focus in [Focus::List, Focus::Detail, Focus::Help, Focus::Operations] {
            u.focus = focus;
            frame(&mut u, width, height);
        }
    }
    u.apply(Msg::Snapshot(state(&[])), &tx);
    u.focus = Focus::List;
    assert!(render(&mut u).contains("services (empty project)"));
    u.on_key(key(KeyCode::Enter), &tx);
    assert!(render(&mut u).contains("no service selected"));
}

#[test]
fn lower_panel_switches_without_stealing_selection_or_losing_logs() {
    let (mut u, tx, mut rx) = ui();
    populated(&mut u);
    u.log_query = "business".into();
    u.log_wrap = true;
    u.log_paused = true;
    u.marked.insert("b".into());
    u.on_key(key(KeyCode::Right), &tx);
    assert_eq!(u.panel, Panel::Detail);
    assert!(u.browser.is_none());
    u.on_key(key(KeyCode::Left), &tx);
    let log = render(&mut u);
    assert!(log.contains("← Logs  Detail →") && log.contains("business-log-message"));
    u.on_key(key(KeyCode::Left), &tx);
    assert_eq!(u.panel, Panel::Logs);
    u.on_key(key(KeyCode::Right), &tx);
    let detail = render(&mut u);
    assert_eq!(u.focus, Focus::List);
    assert!(detail.contains("NAME") && detail.contains("detail: b") && detail.contains("pid 4242"));
    assert!(!detail.contains("business-log-message"));
    u.apply(
        Msg::Log {
            generation: u.log_generation,
            frame: json!({"type":"record","record":{"text":"business-log-arrived-during-detail"}}),
        },
        &tx,
    );
    for ch in ['f', 'w', 'C'] {
        u.on_key(key(KeyCode::Char(ch)), &tx);
    }
    assert_eq!(u.log_scroll, 1);
    assert!(u.log_wrap && u.log_paused);
    u.on_key(key(KeyCode::Left), &tx);
    assert!(render(&mut u).contains("business-log-message"));
    u.on_key(key(KeyCode::Char('f')), &tx);
    assert!(render(&mut u).contains("business-log-arrived-during-detail"));
    u.on_key(key(KeyCode::Char('v')), &tx);
    u.on_key(key(KeyCode::Down), &tx);
    let detail = render(&mut u);
    assert!(detail.contains("detail: a") && detail.contains("pid 4243"), "{detail}");
    assert_eq!(u.targets(), ["b"]);
    u.on_key(key(KeyCode::Char('o')), &tx);
    u.on_key(key(KeyCode::Esc), &tx);
    assert_eq!(u.panel, Panel::Detail);
    u.on_key(key(KeyCode::Char('v')), &tx);
    assert!(render(&mut u).contains("log: svc:a:actions"));
    assert!(rx.try_recv().is_err());
}

#[test]
fn about_shows_the_client_version_and_download_url_even_without_services() {
    let (mut u, tx, mut rx) = ui();
    u.apply(Msg::Snapshot(state(&[])), &tx);
    u.on_key(key(KeyCode::Char('A')), &tx);
    assert_eq!(u.focus, Focus::About);
    let rows = lines(&frame(&mut u, 80, 24));
    println!("About (80x24):\n{}", rows.join("\n"));
    for text in ["About", env!("CARGO_PKG_VERSION"), "Download", "https://github.com/rangechow/daemon-watch"] {
        assert!(rows.iter().any(|row| row.contains(text)), "missing {text}: {rows:#?}");
    }
    for (w, h) in [(1, 1), (8, 4), (32, 10)] {
        frame(&mut u, w, h);
    }
    assert!(rx.try_recv().is_err());
}

#[test]
fn about_popup_blocks_commands_and_preserves_the_session_context() {
    let (mut u, tx, mut rx) = ui();
    u.on_key(key(KeyCode::Left), &tx);
    populated(&mut u);
    u.marked.insert("a".into());
    u.log_source_idx = 1;
    u.log_query = "business".into();
    let context = u.context();
    for exit in [KeyCode::Esc, KeyCode::Enter, KeyCode::Char('q'), KeyCode::Char('A')] {
        u.on_key(key(KeyCode::Char('A')), &tx);
        for ch in ['r', 's', 'x', 'p', 'f', 'w', 'C', '/', ' ', 'v', 'm', 'a'] {
            u.on_key(key(KeyCode::Char(ch)), &tx);
        }
        assert_eq!(u.focus, Focus::About);
        assert_eq!(u.context(), context);
        assert!(!u.log_paused && !u.log_wrap);
        assert_eq!(u.on_key(key(exit), &tx), None);
        assert_eq!(u.focus, Focus::List);
    }
    assert!(render(&mut u).contains("business-log-message"));
    assert!(rx.try_recv().is_err());
}

#[test]
fn about_scrolls_independently_over_the_config_browser() {
    let (mut u, tx, mut rx) = ui();
    u.snap["items"][0]["config_sources"] = json!(["main"]);
    u.on_key(key(KeyCode::Right), &tx);
    assert!(matches!(rx.try_recv().unwrap(), Cmd::Browse { .. }));
    u.on_key(key(KeyCode::Char('A')), &tx);
    assert_eq!(u.focus, Focus::About);
    for (down, up) in [
        (KeyCode::Down, KeyCode::Up),
        (KeyCode::PageDown, KeyCode::PageUp),
        (KeyCode::End, KeyCode::Home),
    ] {
        u.on_key(key(down), &tx);
        frame(&mut u, 32, 7);
        assert!(u.popup_scroll > 0);
        u.on_key(key(up), &tx);
        assert_eq!(u.popup_scroll, 0);
    }
    u.on_key(key(KeyCode::Tab), &tx);
    u.on_key(key(KeyCode::Esc), &tx);
    assert_eq!(u.focus, Focus::List);
    assert!(render(&mut u).contains("config: b:main"));
    u.on_key(key(KeyCode::Esc), &tx);
    assert!(render(&mut u).contains("detail: b"));
    assert!(rx.try_recv().is_err());
}

#[test]
fn detail_scroll_is_independent_clamped_and_reset_on_navigation() {
    let (mut u, tx, _) = ui();
    u.snap["items"][0]["blockers"] = json!((0..36).map(|i| format!("reason-{i:02}")).collect::<Vec<_>>());
    u.log_scroll = 4;
    frame(&mut u, 48, 14);
    u.on_key(key(KeyCode::PageDown), &tx);
    assert!(u.detail_scroll > 0 && !u.log_paused);
    u.on_key(key(KeyCode::End), &tx);
    assert!(lines(&frame(&mut u, 48, 14)).iter().any(|row| row.contains("reason-35")));
    u.on_key(key(KeyCode::Home), &tx);
    assert_eq!(u.detail_scroll, 0);
    u.on_key(key(KeyCode::End), &tx);
    for _ in 0..3 {
        u.on_key(key(KeyCode::Char('+')), &tx);
    }
    let rows = lines(&frame(&mut u, 80, 24));
    assert!(rows[2].contains("detail: b") && !rows.iter().any(|r| r.contains("NAME")));
    u.on_key(key(KeyCode::Esc), &tx);
    assert_eq!(u.panel, Panel::Detail);
    assert_eq!(u.zoom, 0);
    u.on_key(key(KeyCode::Down), &tx);
    assert_eq!(u.detail_scroll, 0);
    assert_eq!(u.log_scroll, 4);
    u.apply(Msg::Snapshot(state(&[])), &tx);
    assert!(render(&mut u).contains("no service selected"));
    for (w, h) in [(1, 1), (8, 4), (30, 10)] {
        frame(&mut u, w, h);
    }
}

#[test]
fn priority_sort_follows_liveness_not_intent_and_keeps_batch_order() {
    let (mut u, tx, _) = ui();
    let mut snapshot = state(&["offline", "agent", "web", "api", "offline-agent"]);
    for i in [0, 4] {
        snapshot["items"][i]["observed_liveness"] = json!("absent");
        snapshot["items"][i]["desired_state"] = json!("running");
        snapshot["items"][i]["instance"] = json!({"pid": 101});
    }
    for i in [1, 4] {
        snapshot["items"][i]["sidecar"] = json!(true);
    }
    u.selected = None;
    u.selection_initialized = false;
    u.apply(Msg::Snapshot(snapshot.clone()), &tx);
    let ids = |u: &Ui| u.services().iter().map(|s| s["service_id"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(ids(&u), ["web", "api", "agent", "offline", "offline-agent"]);
    assert_eq!(u.selected.as_deref(), Some("web"));
    u.marked.extend(["agent".into(), "web".into(), "offline".into()]);
    for _ in 0..2 {
        u.on_key(key(KeyCode::Char('S')), &tx);
        assert_eq!(ids(&u), ["api", "web", "agent", "offline", "offline-agent"]);
        assert_eq!(u.targets(), ["offline", "agent", "web"]);
    }
    snapshot["items"][2]["observed_liveness"] = json!("absent");
    u.apply(Msg::Snapshot(snapshot), &tx);
    let rows = lines(&frame(&mut u, 132, 36));
    assert_eq!(u.table_state.selected(), Some(4));
    assert!(rows.iter().any(|r| r.contains("▶") && r.contains("web") && r.contains("absent")));
    assert!(rows.iter().any(|r| r.contains("detail: web")));
    assert_eq!(u.targets(), ["offline", "agent", "web"]);
    u.service_query = "sidecar".into();
    assert_eq!(ids(&u), ["agent", "offline-agent"]);
}

#[test]
fn table_colors_keep_muted_rows_legible_and_alerts_distinct() {
    use ratatui::style::Color;
    let (mut u, tx, _) = ui();
    let mut s = state(&["worker", "agent", "waiting", "unseen", "broken", "uncertain"]);
    s["items"][0]["hang"] = json!({"confirmed_hung":true});
    s["items"][0]["recovery"] = json!({"state":"exhausted"});
    s["items"][1]["sidecar"] = json!(true);
    for (i, live) in [(2, "absent"), (3, "not_observed"), (4, "zombie"), (5, "unknown")] {
        s["items"][i]["observed_liveness"] = json!(live);
        s["items"][i]["desired_state"] = json!("running");
        s["items"][i]["recovery"] = json!({"state":"allowed"});
    }
    u.selected = Some("worker".into());
    u.apply(Msg::Snapshot(s), &tx);
    let buffer = frame(&mut u, 132, 36);
    let rows = lines(&buffer);
    let cell = |name: &str, word: &str| {
        let y = rows.iter().position(|r| r.contains(name) && r.contains(word)).unwrap();
        let x = rows[y][..rows[y].find(word).unwrap()].chars().count();
        &buffer[(x as u16, y as u16)]
    };
    assert_eq!(cell("worker", "alive").fg, Color::LightGreen);
    assert_eq!(cell("worker", "HUNG").fg, Color::LightRed);
    assert_eq!(cell("worker", "exhausted").fg, Color::LightRed);
    assert_eq!(cell("agent", "◆").fg, Color::LightCyan);
    for word in ["waiting", "absent", "running", "allowed"] {
        assert_eq!(cell("waiting", word).fg, Color::DarkGray);
    }
    assert_eq!(cell("unseen", "unseen").fg, Color::DarkGray);
    assert_eq!(cell("broken", "zombie").fg, Color::LightRed);
    assert_eq!(cell("uncertain", "unknown").fg, Color::Yellow);
    u.selected = Some("waiting".into());
    let selected = frame(&mut u, 132, 36);
    let row = lines(&selected).iter().position(|line| line.contains("▶") && line.contains("waiting")).unwrap();
    let x = rows[row][..rows[row].find("waiting").unwrap()].chars().count();
    assert_eq!(selected[(x as u16, row as u16)].fg, Color::Gray);
    assert_ne!(selected[(x as u16, row as u16)].bg, Color::Gray);
}
