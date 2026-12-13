//! Merge raw counts and totals so short and partially filled periods retain their weight.

use serde::Serialize;
use std::time::Duration;

#[derive(Clone, Debug, Serialize)]
pub struct ProcessWindow {
    pub window_secs: u64,
    pub span_ms: u64,
    pub samples: usize,
    pub cpu_min_percent: Option<f64>,
    pub cpu_avg_percent: Option<f64>,
    pub cpu_peak_percent: Option<f64>,
    pub rss_min_bytes: u64,
    pub rss_avg_bytes: u64,
    pub rss_peak_bytes: u64,
    pub rss_change_bytes: Option<i64>,
}

#[derive(Clone, Copy)]
pub(super) struct Interval {
    pub cpu_ns: u64,
    pub elapsed_ns: u64,
}

impl Interval {
    pub fn percent(self) -> f64 {
        self.cpu_ns as f64 / self.elapsed_ns as f64 * 100.0
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Stats {
    samples: usize,
    rss_sum: u128,
    rss_min: u64,
    rss_max: u64,
    cpu_min: f64,
    cpu_max: f64,
    cpu_ns: u64,
    elapsed_ns: u64,
}

impl Stats {
    pub fn add_rss(&mut self, rss: u64) {
        self.rss_min = if self.samples == 0 { rss } else { self.rss_min.min(rss) };
        self.rss_max = self.rss_max.max(rss);
        self.rss_sum += u128::from(rss);
        self.samples += 1;
    }

    pub fn add_interval(&mut self, interval: Interval) {
        let percent = interval.percent();
        self.add_cpu(percent, percent, interval.cpu_ns, interval.elapsed_ns);
    }

    fn add_cpu(&mut self, min: f64, max: f64, cpu_ns: u64, elapsed_ns: u64) {
        if elapsed_ns == 0 {
            return;
        }
        self.cpu_min = if self.elapsed_ns == 0 { min } else { self.cpu_min.min(min) };
        self.cpu_max = self.cpu_max.max(max);
        self.cpu_ns = self.cpu_ns.saturating_add(cpu_ns);
        self.elapsed_ns += elapsed_ns;
    }

    pub fn merge(&mut self, other: &Self) {
        if self.samples == 0 {
            *self = *other;
            return;
        }
        self.samples += other.samples;
        self.rss_sum += other.rss_sum;
        self.rss_min = self.rss_min.min(other.rss_min);
        self.rss_max = self.rss_max.max(other.rss_max);
        self.add_cpu(other.cpu_min, other.cpu_max, other.cpu_ns, other.elapsed_ns);
    }

    pub fn summary(&self, window: Duration, span: Duration, first_rss: u64, last_rss: u64) -> ProcessWindow {
        let has_cpu = self.elapsed_ns > 0;
        ProcessWindow {
            window_secs: window.as_secs(),
            span_ms: span.as_millis() as u64,
            samples: self.samples,
            cpu_min_percent: has_cpu.then_some(self.cpu_min),
            cpu_avg_percent: has_cpu.then(|| self.cpu_ns as f64 / self.elapsed_ns as f64 * 100.0),
            cpu_peak_percent: has_cpu.then_some(self.cpu_max),
            rss_min_bytes: self.rss_min,
            rss_avg_bytes: (self.rss_sum / self.samples as u128) as u64,
            rss_peak_bytes: self.rss_max,
            rss_change_bytes: if self.samples > 1 {
                i64::try_from(i128::from(last_rss) - i128::from(first_rss)).ok()
            } else {
                None
            },
        }
    }
}
