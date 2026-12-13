//! Keep individual readings for the plots and minute summaries for the day.
//! Neither queue is cloned into runtime snapshots or persisted to disk.

use super::stats::{Interval, ProcessWindow, Stats};
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(super) const SAMPLE_INTERVAL: Duration = Duration::from_secs(5);
pub(super) const MAX_SAMPLE_AGE: Duration = SAMPLE_INTERVAL.saturating_mul(3);
const RECENT: Duration = Duration::from_secs(10 * 60);
const MINUTE: Duration = Duration::from_secs(60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_POINTS: usize = (RECENT.as_secs() / SAMPLE_INTERVAL.as_secs()) as usize + 1;
const MAX_MINUTES: usize = (DAY.as_secs() / MINUTE.as_secs()) as usize + 1;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct ProcessPoint {
    pub offset_ms: u64,
    pub cpu_percent: Option<f64>,
    pub rss_bytes: u64,
}

struct Reading {
    at: Instant,
    rss: u64,
    interval: Option<Interval>,
}

struct Minute {
    first: Instant,
    first_rss: u64,
    stats: Stats,
}

#[derive(Default)]
struct Daily {
    minutes: VecDeque<Minute>,
    total: Stats,
}

impl Daily {
    fn record(&mut self, point: &Reading) -> ProcessWindow {
        let mut expired = false;
        while self.minutes.front().is_some_and(|m| point.at.duration_since(m.first) > DAY) {
            self.minutes.pop_front();
            expired = true;
        }
        // Drop the whole oldest partial minute. Never report an out-of-window peak.
        if expired {
            self.total = Stats::default();
            for minute in &self.minutes {
                self.total.merge(&minute.stats);
            }
        }
        // Charge a CPU interval to its starting minute. Expiring that minute
        // therefore also expires the interval that crosses the boundary.
        if let (Some(last), Some(interval)) = (self.minutes.back_mut(), point.interval) {
            last.stats.add_interval(interval);
            self.total.add_interval(interval);
        }
        if self.minutes.back().is_none_or(|m| point.at.duration_since(m.first) >= MINUTE) {
            if self.minutes.len() == self.minutes.capacity() {
                // Grow in hourly chunks, avoiding an up-front allocation for a whole day.
                self.minutes.reserve_exact(60.min(MAX_MINUTES - self.minutes.len()));
            }
            self.minutes.push_back(Minute {
                first: point.at,
                first_rss: point.rss,
                stats: Stats::default(),
            });
        }
        self.minutes.back_mut().unwrap().stats.add_rss(point.rss);
        self.total.add_rss(point.rss);
        let first = &self.minutes[0];
        self.total.summary(DAY, point.at.duration_since(first.first), first.first_rss, point.rss)
    }
}

#[derive(Default)]
pub(super) struct History {
    recent: VecDeque<Reading>,
    previous_cpu_ns: Option<u64>,
    daily: Daily,
}

pub(super) struct Report {
    pub cpu_percent: Option<f64>,
    pub window: ProcessWindow,
    pub day: ProcessWindow,
    pub points: Arc<[ProcessPoint]>,
}

impl History {
    pub fn interrupt(&mut self) {
        self.previous_cpu_ns = None;
    }

    pub fn record(&mut self, at: Instant, cpu_ns: u64, rss: u64) -> Report {
        if self.recent.back().is_some_and(|p| at <= p.at) {
            *self = Self::default();
        }
        let interval = self.previous_cpu_ns.and_then(|previous| {
            let elapsed = at.duration_since(self.recent.back()?.at);
            if elapsed > MAX_SAMPLE_AGE {
                return None;
            }
            Some(Interval {
                cpu_ns: cpu_ns.checked_sub(previous)?,
                elapsed_ns: elapsed.as_nanos() as u64,
            })
        });
        self.previous_cpu_ns = Some(cpu_ns);
        let point = Reading { at, rss, interval };
        let day = self.daily.record(&point);
        while self.recent.len() >= MAX_POINTS || self.recent.front().is_some_and(|p| at.duration_since(p.at) > RECENT) {
            self.recent.pop_front();
        }
        self.recent.push_back(point);
        let first = &self.recent[0];
        let mut stats = Stats::default();
        let points = self
            .recent
            .iter()
            .enumerate()
            .map(|(i, p)| {
                stats.add_rss(p.rss);
                // The first reading's interval starts outside the plotted span.
                let cpu_percent = p.interval.filter(|_| i != 0).map(|interval| {
                    stats.add_interval(interval);
                    interval.percent()
                });
                ProcessPoint {
                    offset_ms: p.at.duration_since(first.at).as_millis() as u64,
                    cpu_percent,
                    rss_bytes: p.rss,
                }
            })
            .collect();
        Report {
            cpu_percent: interval.map(Interval::percent),
            window: stats.summary(RECENT, at.duration_since(first.at), first.rss, rss),
            day,
            points,
        }
    }

    #[cfg(test)]
    pub(super) fn storage(&self) -> (usize, usize, usize) {
        let bytes = size_of::<Self>() + self.recent.capacity() * size_of::<Reading>() + self.daily.minutes.capacity() * size_of::<Minute>();
        (self.recent.len(), self.daily.minutes.len(), bytes)
    }
}
