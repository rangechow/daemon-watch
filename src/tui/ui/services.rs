//! Service table projection: responsive columns, process metrics and stable scrolling.
use super::{Ui, groups};
use ratatui::Frame;
use ratatui::layout::{Constraint, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, Cell, Row, Table};
use serde_json::Value;

#[derive(Clone, Copy)]
enum Column {
    Name(u16),
    Group(u16),
    State,
    Pid,
    Cpu,
    Memory,
    Uptime,
    Check,
    Intent,
    Recovery,
    Operation,
}

impl Column {
    fn header(self) -> &'static str {
        match self {
            Self::Name(_) => "   NAME",
            Self::Group(_) => "GROUP",
            Self::State => "STATE",
            Self::Pid => "PID",
            Self::Cpu => "CPU%",
            Self::Memory => "MEM",
            Self::Uptime => "UPTIME",
            Self::Check => "CHECK",
            Self::Intent => "INTENT",
            Self::Recovery => "RECOVERY",
            Self::Operation => "OPERATION",
        }
    }

    fn width(self, grouped: bool) -> u16 {
        match self {
            Self::Name(width) => width,
            Self::Group(width) => width,
            Self::State if grouped => 8,
            Self::State => 10,
            Self::Pid | Self::Cpu | Self::Check => 7,
            Self::Memory => 10,
            Self::Uptime if grouped => 10,
            Self::Uptime => 11,
            Self::Intent => 8,
            Self::Recovery => 14,
            Self::Operation => 20,
        }
    }

    fn cell(self, service: &Value, process: &Value, group: &str, marked: bool, selected: bool) -> Cell<'static> {
        let text = match self {
            Self::Name(width) => format!(
                "{}{} {}",
                if marked { "●" } else { " " },
                if service["sidecar"] == true { "◆" } else { " " },
                service_name(service["service_id"].as_str().unwrap_or(""), usize::from(width) - 3)
            ),
            Self::Group(width) => groups::compact(group, width),
            Self::State => {
                let live = service["observed_liveness"].as_str().unwrap_or("-");
                format!(
                    "{}{}",
                    if live == "not_observed" { "unseen" } else { live },
                    if service["observation_fresh"] == false { "*" } else { "" }
                )
            }
            Self::Pid => service["instance"]["pid"]
                .as_i64()
                .filter(|pid| *pid > 0)
                .map(|pid| pid.to_string())
                .unwrap_or("-".into()),
            Self::Cpu => process["cpu_percent"].as_f64().map(|cpu| format!("{cpu:.1}%")).unwrap_or("-".into()),
            Self::Memory => process["rss_bytes"].as_u64().map(memory).unwrap_or("-".into()),
            Self::Uptime => process["uptime_ms"].as_u64().map(uptime).unwrap_or("-".into()),
            Self::Check => match (service["hang"]["confirmed_hung"].as_bool(), service["hang"]["status"].as_str()) {
                (Some(true), _) => "HUNG",
                (_, Some("pass")) => "ok",
                (_, Some("fail")) => "fail",
                (_, Some("checking")) => "pending",
                (_, Some("unknown")) => "unknown",
                _ => "-",
            }
            .into(),
            Self::Intent => {
                if service["included"] != true {
                    "excluded"
                } else if service["management"] == "observe" {
                    "observe"
                } else {
                    service["desired_state"].as_str().unwrap_or("-")
                }
            }
            .into(),
            Self::Recovery => service["recovery"]["state"].as_str().unwrap_or("-").into(),
            Self::Operation => service["operation"]["action"]
                .as_str()
                .map(|action| format!("{action} {}", service["operation"]["phase"].as_str().unwrap_or("")))
                .unwrap_or("-".into()),
        };
        let style = self.style(service, &text, selected);
        Cell::from(text).style(style)
    }

    fn style(self, service: &Value, text: &str, selected: bool) -> Style {
        let live = service["observed_liveness"].as_str().unwrap_or("not_observed");
        let gray = if selected { Color::Gray } else { Color::DarkGray };
        // A stopped service may still have a desired state of running and a cached PID.
        // Dim the entire row consistently, keeping the cursor visible on its own background.
        if matches!(live, "absent" | "not_observed") {
            return Style::default().fg(gray);
        }
        let color = match self {
            Self::State if service["observation_fresh"] == false => Color::Yellow,
            Self::State => match live {
                "alive" => Color::LightGreen,
                "zombie" => Color::LightRed,
                _ => Color::Yellow,
            },
            Self::Name(_) if service["sidecar"] == true => Color::LightCyan,
            _ if text == "-" => gray,
            Self::Group(_) => Color::LightMagenta,
            Self::Cpu => Color::Cyan,
            Self::Memory => Color::LightBlue,
            Self::Check => match text {
                "HUNG" | "fail" => Color::LightRed,
                "ok" => Color::Green,
                _ => Color::Yellow,
            },
            Self::Intent => match text {
                "running" => Color::Green,
                "observe" => Color::Cyan,
                "stopped" => Color::Yellow,
                _ => gray,
            },
            Self::Recovery => match text {
                "blocked" | "exhausted" => Color::LightRed,
                "paused" | "suppressed" | "waiting_retry" => Color::Yellow,
                "allowed" => Color::Green,
                "pending_resume" => Color::LightCyan,
                _ => gray,
            },
            Self::Operation => Color::LightMagenta,
            _ if selected => Color::White,
            _ => Color::Reset,
        };
        let style = Style::default().fg(color);
        if matches!(self, Self::State) || text == "HUNG" {
            style.add_modifier(Modifier::BOLD)
        } else {
            style
        }
    }
}

fn columns(width: u16, group_width: u16) -> Vec<Column> {
    use Column::*;
    const MIN_NAME: u16 = 12;
    let grouped = group_width > 0 && width >= 32;
    let mut columns = vec![Name(MIN_NAME), State];
    // Borders and the selection arrow take four cells. Leave room for the
    // name, state and a short group label before adding optional metrics.
    let mut spare = width.saturating_sub(4 + MIN_NAME + 1 + State.width(grouped));
    let reserved = if grouped { group_width.min(8) + 1 } else { 0 };
    for (threshold, column) in [
        (36, Pid),
        (48, Cpu),
        (58, Memory),
        (72, Uptime),
        (80, Check),
        (96, Intent),
        (112, Recovery),
        (128, Operation),
    ] {
        let cost = column.width(grouped) + 1;
        if width < threshold || spare < reserved + cost {
            break;
        }
        spare -= cost;
        columns.push(column);
    }
    if grouped {
        let group = group_width.min(spare - 1);
        columns.insert(1, Group(group));
        spare -= group + 1;
    }
    columns[0] = Name(MIN_NAME + spare);
    columns
}

// Service IDs are ASCII. Keep the suffix that distinguishes numbered workers.
fn service_name(id: &str, width: usize) -> String {
    if id.is_ascii() && id.len() > width {
        let prefix = width / 2;
        let suffix = width - prefix - 1;
        return format!("{}…{}", &id[..prefix], &id[id.len() - suffix..]);
    }
    id.to_owned()
}

fn memory(bytes: u64) -> String {
    const MIB: f64 = 1_048_576.0;
    let mib = bytes as f64 / MIB;
    if mib >= 1024.0 {
        format!("{:.1} GiB", mib / 1024.0)
    } else {
        format!("{mib:.1} MiB")
    }
}

fn uptime(ms: u64) -> String {
    let seconds = ms / 1000;
    if seconds >= 86400 {
        format!("{}d {:02}:{:02}", seconds / 86400, seconds / 3600 % 24, seconds / 60 % 60)
    } else {
        format!("{:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
    }
}

impl Ui {
    pub(super) fn draw_services(&mut self, f: &mut Frame, area: Rect) {
        let services = self.services();
        let columns = columns(area.width, self.group_labels.width);
        let grouped = matches!(columns.get(1), Some(Column::Group(_)));
        let rows: Vec<Row> = services
            .iter()
            .map(|service| {
                let id = service["service_id"].as_str().unwrap_or("");
                let marked = self.marked.contains(id);
                let selected = self.selected.as_deref() == Some(id);
                let process = self.current_process(service);
                let group = self.group_labels.get(id);
                Row::new(
                    columns
                        .iter()
                        .map(|column| column.cell(service, process, group, marked, selected))
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        let selected = self
            .selected
            .as_ref()
            .and_then(|id| services.iter().position(|service| service["service_id"].as_str() == Some(id)));
        let title = if self.all_services().is_empty() {
            " services (empty project) ".into()
        } else if area.width < 54 {
            format!(" services ({}/{})  marked={} ", services.len(), self.all_services().len(), self.marked.len())
        } else {
            format!(
                " services ({}/{}) │ live first · {} │ marked={} ",
                services.len(),
                self.all_services().len(),
                ["config", "name", "state"][self.service_sort as usize],
                self.marked.len()
            )
        };
        let mut footer = format!(" selected: {}", self.selected.as_deref().unwrap_or("none"));
        let mut legend = String::new();
        if services.iter().any(|s| s["sidecar"] == true) {
            legend.push_str(" │ ◆ sidecar");
        }
        if services.iter().any(|s| s["observation_fresh"] == false) {
            legend.push_str(" │ * stale observation");
        }
        if let Some(id) = &self.selected
            && self.group_labels.width > 0
        {
            // Both corners and the separator take five cells. Keep the legend visible.
            let used = 5 + footer.len() + Line::from(legend.as_str()).width();
            let room = usize::from(area.width).saturating_sub(used);
            if room >= 3 {
                footer.push_str(" │ ");
                footer.push_str(&groups::compact(self.group_labels.get(id), room as u16));
            }
        }
        footer.push_str(&legend);
        footer.push(' ');
        self.table_state.select(selected);
        let widths = columns.iter().map(|column| match column {
            Column::Name(_) => Constraint::Min(column.width(grouped)),
            _ => Constraint::Length(column.width(grouped)),
        });
        let table = Table::new(rows, widths)
            .header(Row::new(columns.iter().map(|column| column.header())).style(Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)))
            .column_spacing(1)
            .block(Block::default().borders(Borders::ALL).title(title).title_bottom(Line::from(footer)))
            .row_highlight_style(Style::default().bg(Color::Indexed(17)).add_modifier(Modifier::BOLD))
            .highlight_symbol("▶ ");
        f.render_stateful_widget(table, area, &mut self.table_state);
    }
}
