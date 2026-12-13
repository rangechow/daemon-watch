//! Log streaming continues while viewing service details or configuration files.
use super::{Cmd, Panel, Ui};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use tokio::sync::mpsc::Sender;

impl Ui {
    pub(super) fn step_toward(&mut self, side: Panel, cmd: &Sender<Cmd>) {
        // Config sits between the two saved panels. Keep the entry side for Esc and session restore.
        if self.browser.is_none() && self.panel != side && self.try_open_browser(cmd) {
            return;
        }
        self.browser = None;
        self.panel = side;
    }

    pub(super) fn panel_block(&self, title: String, width: u16) -> Block<'static> {
        let tab = |active: bool, text: &'static str| {
            if active {
                Span::styled(text, Style::default().fg(Color::Black).bg(Color::LightCyan).add_modifier(Modifier::BOLD))
            } else {
                Span::styled(text, Style::default().fg(Color::Gray))
            }
        };
        let browsing = self.browser.is_some();
        let mut tabs = vec![tab(!browsing && self.panel == Panel::Logs, " ← Logs ")];
        if browsing || self.config_sources().next().is_some() {
            tabs.push(tab(browsing, " Config "));
        }
        tabs.push(tab(!browsing && self.panel == Panel::Detail, " Detail → "));
        let tabs = Line::from(tabs).right_aligned();
        let title = Line::from(title);
        let fits = title.width() + tabs.width() + 4 <= usize::from(width);
        let block = Block::default().borders(Borders::ALL).title(title);
        if fits { block.title_top(tabs) } else { block.title_bottom(tabs) }
    }

    pub(super) fn draw_panel(&mut self, f: &mut Frame, area: Rect) {
        if let Some(browser) = &self.browser {
            let block = self.panel_block(browser.title(), area.width);
            let inner = block.inner(area);
            f.render_widget(block, area);
            self.browser.as_mut().unwrap().draw(f, inner);
            return;
        }
        match self.panel {
            Panel::Logs => self.draw_logs(f, area),
            Panel::Detail => {
                let title = format!(" detail: {} ", self.selected.as_deref().unwrap_or("none"));
                let block = self.panel_block(title, area.width);
                let inner = block.inner(area);
                f.render_widget(block, area);
                if inner.is_empty() {
                    return;
                }
                let paragraph = Paragraph::new(self.detail_lines(inner.width)).wrap(Wrap { trim: false });
                let max = paragraph.line_count(inner.width).saturating_sub(inner.height as usize);
                self.detail_page = inner.height.saturating_sub(1).max(1);
                self.detail_scroll = self.detail_scroll.min(max.min(u16::MAX as usize) as u16);
                f.render_widget(paragraph.scroll((self.detail_scroll, 0)), inner);
            }
        }
    }
}
