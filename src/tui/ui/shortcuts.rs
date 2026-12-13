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
    pub(super) fn service_hints(&self, width: u16) -> Line<'static> {
        let keys: &[Hint] = match self.focus {
            Focus::ServiceFilter => &[("Enter", "apply"), ("Esc", "clear"), ("Backspace", "erase")],
            Focus::List if self.browser.is_some() => &[("Esc", "return to services")],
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
            Focus::List if self.browser.is_some() => &[("?", "help"), ("q", "detach"), ("A", "About")],
            Focus::List => &[("?", "help"), ("q", "detach"), ("A", "About"), ("Q", "end session")],
            _ => &[],
        };
        hints("", width, keys)
    }

    pub(super) fn panel_hints(&self, width: u16) -> Line<'static> {
        match self.focus {
            Focus::Tool => return " Ctrl-A Esc: back to dw │ Ctrl-A Ctrl-A: send Ctrl-A │ keys go to the tool".into(),
            Focus::About => return " Esc close │ ↑↓/PgUp/PgDn scroll │ Home/End │ ? help".into(),
            Focus::Detail | Focus::Operations | Focus::Help => return " ↑↓/PgUp/PgDn scroll │ Home/End │ Enter/Esc close │ d detail │ o operations".into(),
            Focus::Confirm => return " y confirm │ other key cancels".into(),
            Focus::Menu => return " ↑↓ select │ Enter choose │ Esc back".into(),
            Focus::TaskForm => return " Tab field │ Enter next/preview │ Esc cancel".into(),
            Focus::Filter => return hints(" Logs ", width, &[("Enter", "apply"), ("Esc", "clear"), ("Backspace", "erase")]),
            Focus::ServiceFilter => return Line::default(),
            Focus::List => {}
        }
        if let Some(browser) = &self.browser {
            let (motion, action) = if browser.can_open() {
                ("move", ("Enter", "open"))
            } else {
                ("scroll", ("PgUp/PgDn", "page"))
            };
            return hints(
                " Config ",
                width,
                &[
                    ("←→", "panel"),
                    ("Esc", "back"),
                    ("↑↓", motion),
                    action,
                    ("Tab", "source"),
                    ("R", "refresh"),
                    ("⌫", "up"),
                    ("+/-", "zoom"),
                    ("Home/End", "jump"),
                ],
            );
        }
        if self.panel == Panel::Detail {
            return hints(
                " Detail ",
                width,
                &[
                    ("←→", "panel"),
                    ("PgUp/PgDn", "scroll"),
                    ("Home/End", "jump"),
                    ("+/-", "zoom"),
                    ("Esc", if self.zoom > 0 { "reset zoom" } else { "logs" }),
                    ("Tab", "logs"),
                ],
            );
        }
        hints(
            " Logs ",
            width,
            &[
                ("←→", "panel"),
                ("Tab", "source"),
                ("w", if self.log_wrap { "unwrap" } else { "wrap" }),
                ("f", if self.log_paused { "follow" } else { "pause" }),
                ("/", "filter"),
                ("+/-", "zoom"),
                ("PgUp/PgDn", "page"),
                ("C", "clear"),
                ("Esc", "reset"),
            ],
        )
    }
}
