//! Global project, manager and session information above the service list.
use super::{Focus, Ui};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};

const HEADER_ROWS: u16 = 5;
const ID_WIDTH: u16 = 34; // label, full run/session ID and padding
const STATUS_WIDTH: u16 = 40;

fn field<'a>(label: &'static str, value: &'a str) -> Line<'a> {
    Line::from(vec![Span::raw(label).cyan(), Span::raw(value).bold()])
}

fn time_left(deadline: Option<i64>, now: i64) -> String {
    let Some(deadline) = deadline else { return "-".into() };
    let seconds = deadline.saturating_sub(now).max(0) / 1000;
    if seconds >= 100 * 3600 {
        format!("{}d {:02}h", seconds / 86400, seconds / 3600 % 24)
    } else {
        format!("{:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
    }
}

impl Ui {
    pub(super) fn header_height(&self, height: u16) -> u16 {
        // Keep at least eight rows for the two panes. The tool's PTY reserves two header rows.
        if height < HEADER_ROWS + 8 + 1 || self.zoom == 3 || self.focus == Focus::Tool {
            2
        } else {
            HEADER_ROWS
        }
    }

    fn manager_line(&self) -> Line<'_> {
        let status = self.snap["manager_status"].as_str().unwrap_or("connecting");
        let badge = if self.stale.is_some() {
            Span::raw("STALE").black().on_light_red()
        } else if status == "serving" {
            Span::raw(status).light_green()
        } else {
            Span::raw(status.split_once(':').map_or(status, |(name, _)| name)).yellow()
        };
        let access = if self.read_only {
            Span::raw("READ-ONLY").yellow()
        } else {
            Span::raw("control").gray()
        };
        Line::from(vec![badge.bold(), Span::raw("  │  ").dark_gray(), access.bold()])
    }

    fn summary(&self) -> Line<'_> {
        if let Some(error) = &self.stale {
            return Line::from(error.as_str()).light_red();
        }
        if let Some(reason) = self.snap["manager_status"].as_str().and_then(|s| s.strip_prefix("restricted: ")) {
            return Line::from(reason).yellow();
        }
        let mut total = 0;
        let mut alive = 0;
        for service in self.all_services().iter().filter(|s| s["included"] == true) {
            total += 1;
            if service["observed_liveness"] == "alive" {
                alive += 1;
            }
        }
        let ops = self.snap["active_operations"].as_array().map_or(0, Vec::len);
        Line::from(vec![
            Span::raw("alive ").cyan(),
            Span::raw(format!("{alive}/{total}")).bold(),
            Span::raw("  │  ").dark_gray(),
            Span::raw("active ops ").cyan(),
            Span::raw(ops.to_string()).bold(),
        ])
    }

    pub(super) fn draw_header(&self, f: &mut Frame, area: Rect, notice: Option<&str>) {
        let project = self.snap["project_id"].as_str().or(self.project.as_deref()).unwrap_or("?");
        let mode = self.snap["launch_mode"].as_str().unwrap_or("?");
        let run = self.snap["manager_run_id"].as_str().unwrap_or("?");
        let session = self.session["session_id"].as_str().unwrap_or("?");
        let now = crate::util::now_ms();
        let timers = Line::from(vec![
            Span::raw("idle ").cyan(),
            Span::raw(time_left(self.session["idle_deadline_ms"].as_i64(), now)),
            Span::raw("  │  ").dark_gray(),
            Span::raw("lifetime ").cyan(),
            Span::raw(time_left(self.session["max_deadline_ms"].as_i64(), now)),
        ]);
        let mut manager = self.manager_line();
        if area.height < HEADER_ROWS {
            manager.push_span(format!("  │  project {project}  │  {mode}"));
            let lines = if self.focus == Focus::Tool {
                let mut session_line = field("session ", session);
                session_line.push_span("  │  ");
                session_line.spans.extend(timers.spans);
                vec![manager, session_line]
            } else {
                if let Some(space) = usize::from(area.width).checked_sub(manager.width()) {
                    manager.spans.extend(self.global_hints(space as u16).spans);
                }
                vec![self.service_hints(area.width), manager]
            };
            f.render_widget(Paragraph::new(lines), area);
            return;
        }

        let width = area.width.saturating_sub(2);
        let mut block = Block::bordered()
            .border_style(if self.stale.is_some() { Color::LightRed } else { Color::Cyan })
            .title_top(self.service_hints(width));
        if let Some(message) = notice {
            block = block.title_bottom(Line::from(format!(" {message} ")).yellow().bold());
        } else {
            let brand = concat!(" dw ", env!("CARGO_PKG_VERSION"), " ");
            block = block
                .title_bottom(Line::from(brand).bold())
                .title_bottom(self.global_hints(width.saturating_sub(brand.len() as u16 + 1)).right_aligned());
        }
        let inner = block.inner(area);
        f.render_widget(block, area);

        if inner.width < ID_WIDTH + STATUS_WIDTH {
            manager.push_span(format!("  │  project {project}"));
            let mut summary = self.summary();
            summary.push_span(format!("  │  {mode}"));
            f.render_widget(Paragraph::new(vec![manager, summary, timers]), inner);
            return;
        }

        let ids = [field(" project ", project), field(" run     ", run), field(" session ", session)];
        let left = (ids[0].width() + 1).clamp(ID_WIDTH.into(), (inner.width - STATUS_WIDTH).into()) as u16;
        manager.push_span(Span::raw("  │  ").dark_gray());
        manager.push_span(mode);
        for ((row, id), mut info) in inner.rows().zip(ids).zip([manager, self.summary(), timers]) {
            let truncated = id.width() > usize::from(left);
            f.render_widget(
                id,
                Rect {
                    width: left - u16::from(truncated),
                    ..row
                },
            );
            if truncated {
                f.render_widget(
                    "…",
                    Rect {
                        x: row.x + left - 1,
                        width: 1,
                        ..row
                    },
                );
            }
            info.spans.insert(0, Span::raw("│  ").dark_gray());
            f.render_widget(
                info,
                Rect {
                    x: row.x + left,
                    width: row.width - left,
                    ..row
                },
            );
        }
    }
}
