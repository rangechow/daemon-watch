//! Keyboard hints follow the pane that receives each key.
use super::{Focus, Panel, Ui};
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};

type Hint = (&'static str, &'static str);

// Keep keys and descriptions together, even during a resize.
fn hints(label: &'static str, width: u16, keys: &[Hint]) -> Line<'static> {
    let mut line = Line::default();
    if !label.is_empty() {
        line.push_span(Span::raw(label).black().on_light_cyan().bold());
    }
    let mut available = usize::from(width).saturating_sub(line.width());
    for &(key, description) in keys {
        let size = Span::raw(key).width() + Span::raw(description).width() + 3;
        if size > available {
            continue;
        }
        available -= size;
        line.push_span(" ");
        line.push_span(Span::raw(key).light_cyan().bold());
        line.push_span(Span::raw(format!(" {description} ")).gray());
    }
    line
}

impl Ui {
    pub(super) fn search_input(&self) -> Option<&str> {
        match self.focus {
            Focus::LogSearch => Some(&self.log_query),
            Focus::List => self.browser.as_ref()?.search_input(),
            _ => None,
        }
    }

    pub(super) fn service_hints(&self, width: u16) -> Line<'static> {
        let keys: &[Hint] = match self.focus {
            Focus::ServiceFilter => &[("Enter", "apply"), ("Esc", "clear"), ("Backspace", "erase")],
            Focus::List if self.search_input().is_some() || self.browser.as_ref().is_some_and(|b| b.in_list()) => &[],
            Focus::List if self.browser.is_some() => &[("↑↓", "select"), ("j/k", "select")],
            Focus::List => &[
                ("↑↓", "select"),
                ("Enter", "detail"),
                ("m", "menu"),
                ("Space", "mark"),
                ("g", "filter"),
                ("S", "sort"),
            ],
            _ => &[],
        };
        let mut line = hints(" Services ", width, keys);
        if self.focus == Focus::List && self.browser.is_none() {
            let extra: &[Hint] = if self.control_reason().is_none() {
                &[
                    ("s", "start"),
                    ("x", "stop"),
                    ("r", "restart"),
                    ("L", "reload"),
                    ("o", "results"),
                    ("a", "tasks"),
                ]
            } else {
                &[("o", "results")]
            };
            line.spans.extend(hints("", width.saturating_sub(line.width() as u16), extra).spans);
        }
        line
    }

    pub(super) fn global_hints(&self, width: u16) -> Line<'static> {
        let keys: &[Hint] = match self.focus {
            Focus::List if self.search_input().is_some() => &[],
            Focus::List if self.browser.is_some() => &[("?", "help"), ("q", "detach"), ("A", "About")],
            Focus::List => &[("?", "help"), ("q", "detach"), ("A", "About"), ("Q", "end session")],
            _ => &[],
        };
        hints("", width, keys)
    }

    pub(super) fn panel_hints(&self, width: u16) -> Line<'static> {
        if let Some(query) = self.search_input() {
            let mut line = Line::from(Span::raw(format!(" /{query} ")).black().on_light_yellow());
            if line.width() >= usize::from(width) {
                return line.right_aligned();
            }
            let keys = &[("Enter", "apply"), ("Esc", "clear"), ("Backspace", "erase")];
            line.spans.extend(hints("", width - line.width() as u16, keys).spans);
            return line;
        }
        match self.focus {
            Focus::Tool => return " Ctrl-A Esc: back to dw │ Ctrl-A Ctrl-A: send Ctrl-A │ keys go to the tool".into(),
            Focus::About => return " Esc close │ ↑↓/PgUp/PgDn scroll │ Home/End │ ? help".into(),
            Focus::Detail | Focus::Operations | Focus::Help => return " ↑↓/PgUp/PgDn scroll │ Home/End │ Enter/Esc close │ d detail │ o operations".into(),
            Focus::Confirm => return " y confirm │ other key cancels".into(),
            Focus::Menu if self.is_log_source_menu() => return hints(" Log sources ", width, &[("↑↓", "select"), ("Enter", "switch"), ("Esc/l", "cancel")]),
            Focus::Menu => return " ↑↓ select │ Enter choose │ Esc back".into(),
            Focus::TaskForm => return " Tab field │ Enter next/preview │ Esc cancel".into(),
            Focus::LogSearch | Focus::ServiceFilter => return Line::default(),
            Focus::List => {}
        }
        if let Some(browser) = &self.browser {
            let mut keys = if browser.in_list() {
                vec![("↑↓", "select"), ("Enter", "open"), ("Esc/l", "cancel"), ("⌫", "up")]
            } else {
                vec![("l", "list"), ("←", "detail")]
            };
            if browser.cycles_files() {
                keys.push(("Tab", "file"));
            } else if self.config_sources().nth(1).is_some() {
                keys.push(("Tab", "source"));
            }
            if browser.has_search() {
                keys.insert(0, ("n/N", "next/prev"));
                keys.insert(1, ("Esc", "clear"));
            }
            keys.extend([("/", "find"), ("R", "refresh"), ("PgUp/PgDn", "page"), ("Home/End", "jump"), ("+/-", "zoom")]);
            return hints(if browser.in_list() { " Config list " } else { " Config " }, width, &keys);
        }
        if self.panel == Panel::Detail {
            return hints(
                " Detail ",
                width,
                &[
                    if self.config_sources().next().is_some() {
                        ("←→", "panel")
                    } else {
                        ("←", "logs")
                    },
                    ("PgUp/PgDn", "scroll"),
                    ("Home/End", "jump"),
                    ("+/-", "zoom"),
                    ("Esc", if self.zoom > 0 { "reset zoom" } else { "logs" }),
                    ("Tab", "logs"),
                ],
            );
        }
        if !self.log_query.is_empty() {
            return hints(
                " Logs ",
                width,
                &[
                    ("n/N", "next/prev"),
                    ("l", "list"),
                    ("Esc", "clear"),
                    ("/", "find"),
                    ("f", if self.log_paused { "follow" } else { "pause" }),
                    ("w", if self.log_wrap { "unwrap" } else { "wrap" }),
                    ("Tab", "source"),
                    ("+/-", "zoom"),
                    ("PgUp/PgDn", "page"),
                ],
            );
        }
        hints(
            " Logs ",
            width,
            &[
                ("→", "detail"),
                ("l", "list"),
                ("Tab", "source"),
                ("w", if self.log_wrap { "unwrap" } else { "wrap" }),
                ("f", if self.log_paused { "follow" } else { "pause" }),
                ("/", "find"),
                ("+/-", "zoom"),
                ("PgUp/PgDn", "page"),
                ("C", "clear"),
                ("Esc", "reset"),
            ],
        )
    }
}
