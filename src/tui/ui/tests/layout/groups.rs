//! Group labels in the service table, selection footer and shared detail view.
use super::*;

#[test]
fn group_column_shows_memberships_beside_the_service_name() {
    let (mut u, tx, _) = ui();
    let mut snapshot = state(&["api", "worker", "db"]);
    snapshot["groups"] = json!({
        "web":{"members":["api"],"after":["backend"]},
        "backend":{"members":["api","worker"]},
    });
    u.selected = Some("api".into());
    u.apply(Msg::Snapshot(snapshot), &tx);
    populated(&mut u);
    for (width, height) in [(80, 24), (132, 36)] {
        let rows = lines(&frame(&mut u, width, height));
        println!("Group preview ({width}x{height}):\n{}", rows.join("\n"));
        let header = rows.iter().position(|row| row.contains("NAME")).unwrap();
        let labels: Vec<_> = rows[header].split_whitespace().collect();
        assert_eq!(&labels[1..4], &["NAME", "GROUP", "STATE"]);
        assert!(labels.contains(&"CHECK"));
        if width == 132 {
            assert!(labels.contains(&"OPERATION"));
            assert!(rows[header + 1].contains("@backend, @web"));
        } else {
            assert!(rows[header + 1].contains("@web +1"));
        }
        assert!(rows[header + 2].contains("@backend") && !rows[header + 2].contains("@web"));
        assert!(rows[header + 3].split_whitespace().any(|word| word == "-"));
        assert!(rows[header + 4].contains("selected: api │ @backend, @web"));
        for row in &rows[header + 1..=header + 3] {
            assert!(
                row.contains("alive") && row.contains("128.0 MiB") && row.contains("1d 01:01") && row.contains("ok"),
                "{row}"
            );
        }
    }
    u.on_key(key(KeyCode::Down), &tx);
    let narrow = lines(&frame(&mut u, 30, 16));
    assert!(narrow.iter().any(|r| r.contains("selected: worker │ @backend")));
    assert!(!narrow.iter().any(|r| r.contains("GROUP")));
    u.on_key(key(KeyCode::Enter), &tx);
    assert!(render(&mut u).contains("groups: @backend"));
}

#[test]
fn compressed_names_keep_worker_numbers_and_signal_incomplete_group_ids() {
    let (mut u, tx, _) = ui();
    let mut snapshot = state(&["background-worker-20", "background-worker-21", "worker"]);
    snapshot["groups"] = json!({"backend1":{"members":["background-worker-20","background-worker-21","worker"]}});
    u.selected = Some("worker".into());
    u.apply(Msg::Snapshot(snapshot), &tx);
    let rows = lines(&frame(&mut u, 80, 24));
    for suffix in ["-20", "-21"] {
        assert!(
            rows.iter().any(|row| row.contains(suffix) && row.contains("back…") && row.contains("@backen…")),
            "{rows:?}"
        );
    }
    let narrow = lines(&frame(&mut u, 30, 16));
    assert!(narrow.iter().any(|r| r.contains("selected: worker │ @backen…")), "{narrow:?}");
    u.snap["items"][0]["observation_fresh"] = json!(false);
    let short = lines(&frame(&mut u, 48, 16));
    assert!(short.iter().any(|r| r.contains("* stale observation")), "{short:?}");
}

#[test]
fn membership_refresh_respects_explicit_all_and_ignores_automatic_selectors() {
    let (mut u, tx, _) = ui();
    assert!(!render(&mut u).contains("GROUP"));
    let mut snapshot = state(&["b", "a"]);
    snapshot["groups"] = json!({"all":{"members":["b"]},"later":{"members":["a"],"after":["all"]}});
    u.apply(Msg::Snapshot(snapshot.clone()), &tx);
    u.service_query = "@all".into();
    u.marked.insert("b".into());
    let first = lines(&frame(&mut u, 80, 24));
    assert!(first.iter().any(|row| row.contains('●') && row.contains("@all") && !row.contains("@later")));
    u.service_query.clear();
    snapshot["groups"] = json!({"a-long-group-name-for-testing":{"members":["b"]}});
    u.apply(Msg::Snapshot(snapshot.clone()), &tx);
    let rows = lines(&frame(&mut u, 80, 24));
    assert!(rows.iter().any(|r| r.contains('●') && r.contains("@a-long…")));
    assert!(!rows.iter().any(|r| r.contains("@all")));
    u.on_key(key(KeyCode::Char('v')), &tx);
    assert!(render(&mut u).contains("groups: @a-long-group-name-for-testing"));
    snapshot["groups"] = json!({"empty":{"members":[]}});
    u.apply(Msg::Snapshot(snapshot), &tx);
    let empty = render(&mut u);
    assert!(!empty.contains("GROUP") && !empty.contains("@a-long"));
    assert_eq!(u.targets(), ["b"]);
}
