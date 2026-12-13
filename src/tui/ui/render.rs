use super::{Focus, Ui};
use crate::tui::screen::render_screen;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap};
use std::time::Duration;

fn centered(a: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(a.width);
    let h = h.min(a.height);
    Rect {
        x: a.x + (a.width - w) / 2,
        y: a.y + (a.height - h) / 2,
        width: w,
        height: h,
    }
}

impl Ui {
    pub(super) fn draw(&mut self, f: &mut Frame) {
        let area = f.area();
        let rows = Layout::vertical([Constraint::Length(self.header_height(area.height)), Constraint::Min(0), Constraint::Length(1)]).split(area);
        let notice = self
            .notices
            .back()
            .filter(|(t, _)| t.elapsed() < Duration::from_secs(6))
            .map(|(_, n)| n.as_str());
        // Modal dialogs can cover the global box. Keep their validation errors visible.
        let header_notice = rows[0].height > 2 && matches!(self.focus, Focus::List | Focus::Filter | Focus::ServiceFilter);
        self.draw_header(f, rows[0], notice.filter(|_| header_notice));
        let foot = match notice {
            Some(message) if !header_notice => Line::from(message).yellow(),
            _ => self.panel_hints(area.width),
        };
        f.render_widget(Paragraph::new(foot).style(Style::default().fg(Color::White).bg(Color::DarkGray)), rows[2]);
        if self.focus == Focus::Tool {
            self.draw_tool(f, rows[1]);
        } else {
            let body = rows[1];
            // Like process-compose, short lists leave their unused height to the lower pane.
            let cap = (u32::from(body.height) * [50, 35, 20, 0][self.zoom as usize] / 100) as u16;
            let table_height = if self.zoom == 3 {
                0
            } else if body.height < 8 {
                body.height / 2
            } else {
                (self.visible_count().saturating_add(3).min(u16::MAX as usize) as u16)
                    .min(cap.max(4))
                    .min(body.height.saturating_sub(3))
            };
            let panes = Layout::vertical([Constraint::Length(table_height), Constraint::Min(0)]).split(body);
            if table_height > 0 {
                self.draw_services(f, panes[0]);
            }
            self.draw_panel(f, panes[1]);
        }
        let dialog = Rect {
            height: area.height.saturating_sub(rows[2].height),
            ..area
        };
        if self.focus == Focus::Confirm
            && let Some((a, t, params, p)) = &self.confirm
        {
            let r = centered(dialog, 90, 18);
            f.render_widget(Clear, r);
            let issues: Vec<String> = p["targets"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter(|x| x["issues"].as_array().map(|i| !i.is_empty()).unwrap_or(false))
                        .map(|x| format!("{}: {}", x["service_id"].as_str().unwrap_or(""), x["issues"]))
                        .collect()
                })
                .unwrap_or_default();
            let down: Vec<&str> = p["affected_downstream"]
                .as_array()
                .map(|a| a.iter().filter_map(|x| x["service"].as_str()).collect())
                .unwrap_or_default();
            let groups = p["strong_groups"].as_array().map(|g| g.len()).unwrap_or(0);
            f.render_widget(
                Paragraph::new(format!(
                    "{a} → {}\n\nstrong groups in scope: {groups}\ndependents outside the selection: {}\n{}\n{}\nparameters: {}\nimpact: {}\ny = confirm, other key = cancel.",
                    t.join(", "),
                    if down.is_empty() { "none".to_string() } else { down.join(", ") },
                    if issues.is_empty() { String::new() } else { format!("problems: {}", issues.join("; ")) },
                    p["description"].as_str().unwrap_or("The displayed target list is fixed for this request."),
                    params.keys().cloned().collect::<Vec<_>>().join(", "),
                    self.impact_description(a, p)
                ))
                .block(Block::default().borders(Borders::ALL).title(" confirm "))
                .wrap(Wrap { trim: true }),
                r,
            );
        }
        if self.focus == Focus::Menu {
            let r = centered(dialog, 90, (self.menu.len() as u16 + 4).min(22));
            f.render_widget(Clear, r);
            let items: Vec<ListItem> = self
                .menu
                .iter()
                .map(|m| {
                    ListItem::new(format!(
                        "{}{}",
                        m.label,
                        m.disabled.as_ref().map(|s| format!(" — unavailable: {s}")).unwrap_or_default()
                    ))
                    .style(Style::default().fg(if m.disabled.is_some() { Color::DarkGray } else { Color::White }))
                })
                .collect();
            let mut state = ListState::default();
            state.select(Some(self.menu_index));
            f.render_stateful_widget(
                List::new(items)
                    .block(Block::default().borders(Borders::ALL).title(format!(" {} (↑↓ Enter, Esc) ", self.menu_title)))
                    .highlight_style(Style::default().add_modifier(Modifier::REVERSED)),
                r,
                &mut state,
            );
        }
        if self.focus == Focus::TaskForm
            && let Some(form) = &self.form
        {
            let r = centered(dialog, 90, (form.fields.len() as u16 * 2 + 5).min(26));
            f.render_widget(Clear, r);
            let lines: Vec<Line> = form
                .fields
                .iter()
                .enumerate()
                .flat_map(|(i, field)| {
                    [
                        Line::styled(
                            format!(
                                "{} {} {} allowed={}",
                                if i == form.index { "▶" } else { " " },
                                field.name,
                                if field.spec["required"] == true { "(required)" } else { "(optional)" },
                                field.spec["allowed"]
                            ),
                            Style::default().fg(if i == form.index { Color::Yellow } else { Color::Gray }),
                        ),
                        Line::from(format!("  {}", field.value)),
                    ]
                })
                .collect();
            f.render_widget(
                Paragraph::new(lines)
                    .scroll(((form.index * 2).saturating_sub(r.height.saturating_sub(5) as usize) as u16, 0))
                    .block(
                        Block::default()
                            .borders(Borders::ALL)
                            .title(format!(" task {} — Tab fields, Enter next/preview, Esc cancel ", form.name)),
                    ),
                r,
            );
        }
        if matches!(self.focus, Focus::Filter | Focus::ServiceFilter) {
            let r = Rect {
                x: area.x + 1,
                y: if self.focus == Focus::ServiceFilter && self.zoom < 3 && !rows[1].is_empty() {
                    rows[1].y
                } else {
                    area.y + area.height.saturating_sub(3)
                },
                width: area.width.saturating_sub(2),
                height: 1,
            };
            f.render_widget(
                Paragraph::new(if self.focus == Focus::ServiceFilter {
                    let prompt = if r.width < 54 { "filter" } else { "services (@group, tag, name, state)" };
                    format!("{prompt}: {}", self.service_query)
                } else {
                    format!("/{}", self.filter_input)
                })
                .style(Style::default().fg(Color::Black).bg(Color::Yellow)),
                r,
            );
        }
        self.draw_popup(f, area);
    }

    fn impact_description(&self, action: &str, plan: &serde_json::Value) -> String {
        let declared = action
            .strip_prefix("tool:")
            .map(|n| &self.config["tools"][n])
            .or_else(|| action.strip_prefix("task:").map(|n| &self.config["actions"][n]));
        if let Some(d) = declared {
            format!(
                "concurrency={}, pause recovery={}, timeout={}, idle={}, max runtime={}",
                d["concurrency"], d["pause_recovery"], d["timeout"], d["idle_timeout"], d["max_runtime"]
            )
        } else {
            plan["impact"].as_str().unwrap_or("only the displayed targets are changed").into()
        }
    }

    fn draw_tool(&self, f: &mut Frame, area: Rect) {
        let title = format!(" tool {} │ {} ", self.term_task.as_deref().unwrap_or(""), self.term_status);
        let block = Block::default().borders(Borders::ALL).title(title);
        let inner = block.inner(area);
        f.render_widget(block, area);
        if let Some(t) = &self.term {
            render_screen(f, inner, t);
        }
    }
}
