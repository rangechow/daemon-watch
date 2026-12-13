//! Shared service details for the lower pane and the read-only popup.
use super::{Ui, scatter};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use serde_json::Value;

const MIB: u64 = 1_048_576;

fn value(value: &Value) -> String {
    if value.is_null() {
        "-".into()
    } else if let Some(text) = value.as_str() {
        text.into()
    } else {
        value.to_string()
    }
}

fn cpu(percent: &Value) -> String {
    percent.as_f64().map(|n| format!("{n:.1}%")).unwrap_or_else(|| "-".into())
}

fn rss(bytes: &Value) -> String {
    bytes
        .as_u64()
        .map(|n| format!("{:.1} MiB", n as f64 / MIB as f64))
        .unwrap_or_else(|| "-".into())
}

fn seconds(ms: &Value) -> String {
    ms.as_u64().map(|n| format!("{}s", n / 1000)).unwrap_or_else(|| "-".into())
}

fn append_process(lines: &mut Vec<Line<'static>>, process: &Value, width: u16) {
    lines.push(Line::from(format!(
        "CPU {}  RSS {}  uptime {}  {}  uid {}",
        cpu(&process["cpu_percent"]),
        rss(&process["rss_bytes"]),
        seconds(&process["uptime_ms"]),
        process["name"].as_str().unwrap_or("-"),
        value(&process["uid"]),
    )));

    let duration = append_summary(lines, &process["window"]);
    append_summary(lines, &process["day"]);
    if let Some(duration) = duration {
        scatter::append(lines, process, &duration, width);
    }
}

fn append_summary(lines: &mut Vec<Line<'static>>, window: &Value) -> Option<String> {
    let duration = crate::util::fmt_duration_ms(window["window_secs"].as_u64()?.saturating_mul(1000));
    let samples = value(&window["samples"]);
    let unit = if window["samples"] == 1 { "sample" } else { "samples" };
    let span = match window["span_ms"].as_u64().map(|ms| ms / 1000) {
        Some(s) if s >= 3600 => format!("{}h{:02}m{:02}s", s / 3600, s / 60 % 60, s % 60),
        _ => seconds(&window["span_ms"]),
    };
    let change = match window["rss_change_bytes"].as_i64() {
        None => "-".into(),
        Some(0) => "0.0 MiB".into(),
        Some(n) if n.unsigned_abs() < MIB => format!("{:+.1} KiB", n as f64 / 1024.0),
        Some(n) => format!("{:+.1} MiB", n as f64 / MIB as f64),
    };
    lines.push(Line::from(format!("Last {duration}  ·  {samples} {unit} over {span}")));
    lines.push(Line::styled(
        format!(
            "  CPU avg {}  min {}  max {}",
            cpu(&window["cpu_avg_percent"]),
            cpu(&window["cpu_min_percent"]),
            cpu(&window["cpu_peak_percent"])
        ),
        Style::default().fg(Color::Cyan),
    ));
    lines.push(Line::styled(
        format!(
            "  RSS avg {}  min {}  max {}  change {change}",
            rss(&window["rss_avg_bytes"]),
            rss(&window["rss_min_bytes"]),
            rss(&window["rss_peak_bytes"])
        ),
        Style::default().fg(Color::LightBlue),
    ));
    Some(duration)
}

impl Ui {
    pub(super) fn detail_lines(&self, width: u16) -> Vec<Line<'static>> {
        let Some(s) = self.selected_svc() else {
            return vec![Line::from("no service selected")];
        };
        let mut lines = vec![
            Line::styled(
                format!(
                    "{} ({})  mode {}  {}  {}{}",
                    s["service_id"].as_str().unwrap_or(""),
                    s["display_name"].as_str().unwrap_or(""),
                    s["mode"].as_str().unwrap_or(""),
                    if s["enabled"] == true { "enabled" } else { "DISABLED" },
                    s["management"].as_str().unwrap_or(""),
                    if s["sidecar"] == true { "  ◆ sidecar" } else { "" }
                ),
                Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD),
            ),
            Line::from(format!(
                "intent {}  liveness {}{}  pid {}  ({})",
                s["desired_state"].as_str().unwrap_or("-"),
                s["observed_liveness"].as_str().unwrap_or(""),
                if s["observation_fresh"] == false { " (stale)" } else { "" },
                s["instance"]["pid"].as_i64().map(|p| p.to_string()).unwrap_or("-".into()),
                s["observation"]["reason"].as_str().unwrap_or("")
            )),
        ];
        append_process(&mut lines, self.current_process(s), width);
        if self.group_labels.width > 0 {
            let groups = self.group_labels.get(s["service_id"].as_str().unwrap_or(""));
            lines.push(Line::from(format!("groups: {groups}")));
        }
        lines.extend([
            Line::from(format!(
                "hang check {}  fail {} pass {}  confirmed {}  {}",
                s["hang"]["status"].as_str().unwrap_or("-"),
                value(&s["hang"]["fail_streak"]),
                value(&s["hang"]["success_streak"]),
                match s["hang"]["confirmed_hung"].as_bool() {
                    Some(true) => "HUNG",
                    Some(false) => "not hung",
                    None => "-",
                },
                s["hang"]["last_reason"].as_str().unwrap_or("")
            )),
            Line::from(format!(
                "recovery {}  used {}/{} reserved {}  on_hang {}",
                s["recovery"]["state"].as_str().unwrap_or(""),
                value(&s["recovery"]["used"]),
                value(&s["recovery"]["limit"]),
                value(&s["recovery"]["reserved"]),
                s["recovery"]["on_hang"].as_str().unwrap_or("")
            )),
            Line::from(format!(
                "depends on: {}",
                s["depends_on"]
                    .as_object()
                    .map(|m| m
                        .iter()
                        .map(|(k, v)| format!("{k}({})", v.as_str().unwrap_or("")))
                        .collect::<Vec<_>>()
                        .join(", "))
                    .filter(|deps| !deps.is_empty())
                    .unwrap_or_else(|| "-".into())
            )),
        ]);
        if s["allow_runtime_args"] == true {
            lines.push(Line::from(format!("runtime arguments: {} saved", s["runtime_arg_count"].as_u64().unwrap_or(0))));
        }
        if let Some(op) = s["operation"].as_object() {
            lines.push(Line::styled(
                format!(
                    "operation {} {} {}",
                    op.get("operation_id").and_then(Value::as_str).unwrap_or("-"),
                    op.get("action").and_then(Value::as_str).unwrap_or("-"),
                    op.get("phase").and_then(Value::as_str).unwrap_or("-")
                ),
                Style::default().fg(Color::Yellow),
            ));
        }
        for x in s["suppressions"].as_array().into_iter().flatten() {
            lines.push(Line::styled(
                format!(
                    "suppression {} {}: {}",
                    x["id"].as_str().unwrap_or(""),
                    x["kind"].as_str().unwrap_or(""),
                    x["reason"].as_str().unwrap_or("")
                ),
                Style::default().fg(Color::Yellow),
            ));
        }
        for b in s["safety_blocks"].as_array().into_iter().flatten() {
            lines.push(Line::styled(
                format!(
                    "BLOCK {} {}: {}",
                    b["id"].as_str().unwrap_or(""),
                    b["kind"].as_str().unwrap_or(""),
                    b["reason"].as_str().unwrap_or("")
                ),
                Style::default().fg(Color::Red),
            ));
        }
        for b in s["blockers"].as_array().into_iter().flatten() {
            lines.push(Line::styled(
                format!("recovery blocked: {}", b.as_str().unwrap_or("")),
                Style::default().fg(Color::DarkGray),
            ));
        }
        if s["last_exit"].is_object() {
            lines.push(Line::from(format!(
                "last exit code {} signal {}",
                value(&s["last_exit"]["code"]),
                value(&s["last_exit"]["signal"])
            )));
        }
        lines
    }
}
