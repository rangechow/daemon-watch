use super::ProcessWindow;
use super::history::{History, SAMPLE_INTERVAL};
use std::time::{Duration, Instant};

const SECOND: u64 = 1_000_000_000;
const DAY: u64 = 86_400;

fn cpu(w: &ProcessWindow) -> (Option<f64>, Option<f64>, Option<f64>) {
    (w.cpu_min_percent, w.cpu_avg_percent, w.cpu_peak_percent)
}

fn rss(w: &ProcessWindow) -> (u64, u64, u64, Option<i64>) {
    (w.rss_min_bytes, w.rss_avg_bytes, w.rss_peak_bytes, w.rss_change_bytes)
}

#[test]
fn first_sample_and_uneven_intervals_distinguish_cpu_time_from_rss_samples() {
    let mut history = History::default();
    let start = Instant::now();
    let first = history.record(start, SECOND, 200);
    assert_eq!(first.cpu_percent, None);
    assert_eq!((first.window.window_secs, first.day.window_secs), (600, DAY));
    for w in [&first.window, &first.day] {
        assert_eq!((w.samples, w.span_ms), (1, 0));
        assert_eq!(cpu(w), (None, None, None));
        assert_eq!(rss(w), (200, 200, 200, None));
    }
    let second = history.record(start + Duration::from_secs(5), 11 * SECOND, 300);
    assert_eq!(second.cpu_percent, Some(200.0));
    assert_eq!(second.window.rss_change_bytes, Some(100));
    // Exactly 15 seconds is still a valid CPU interval.
    let third = history.record(start + Duration::from_secs(20), 18_500_000_000, 100);
    assert_eq!(third.cpu_percent, Some(50.0));
    for w in [&third.window, &third.day] {
        assert_eq!((w.samples, w.span_ms), (3, 20_000));
        assert_eq!(cpu(w), (Some(50.0), Some(87.5), Some(200.0)));
        assert_eq!(rss(w), (100, 200, 300, Some(-100)));
    }
    let points = third.points.iter().map(|p| (p.offset_ms, p.cpu_percent, p.rss_bytes)).collect::<Vec<_>>();
    assert_eq!(points, [(0, None, 200), (5000, Some(200.0), 300), (20_000, Some(50.0), 100)]);
}

#[test]
fn invalid_cpu_intervals_do_not_bridge_gaps_or_discard_good_samples() {
    let mut history = History::default();
    let start = Instant::now();
    history.record(start, 0, 100);
    history.record(start + Duration::from_secs(5), 5 * SECOND, 100);
    history.interrupt();
    let mut record = |ms, ns, rss| history.record(start + Duration::from_millis(ms), ns, rss);
    assert_eq!(record(10_000, 90 * SECOND, 200).cpu_percent, None);
    record(15_000, 92_500_000_000, 200);
    assert_eq!(record(30_001, 1000 * SECOND, 0).cpu_percent, None);
    record(35_001, 1_002_500_000_000, 100);
    assert_eq!(record(40_001, 0, 100).cpu_percent, None);
    let report = record(45_001, 0, 0);
    assert_eq!(report.cpu_percent, Some(0.0));
    let percentages = report.points.iter().map(|p| p.cpu_percent).collect::<Vec<_>>();
    assert_eq!(percentages, [None, Some(100.0), None, Some(50.0), None, Some(50.0), None, Some(0.0)]);
    for w in [&report.window, &report.day] {
        assert_eq!((w.samples, w.span_ms), (8, 45_001));
        assert_eq!(cpu(w), (Some(0.0), Some(50.0), Some(100.0)));
        assert_eq!(rss(w), (0, 100, 200, Some(-100)));
    }
}

#[test]
fn ten_minute_cutoff_excludes_the_crossing_cpu_interval() {
    let mut history = History::default();
    let start = Instant::now();
    history.record(start, 0, 1000);
    for n in 1..60 {
        history.record(start + Duration::from_secs(10 * n), 20 * SECOND, 100);
    }
    let at = history.record(start + Duration::from_secs(600), 20 * SECOND, 100);
    assert_eq!((at.window.samples, at.window.span_ms, at.window.cpu_peak_percent), (61, 600_000, Some(200.0)));
    let after = history.record(start + Duration::from_secs(605), 20 * SECOND, 100);
    assert_eq!((after.window.samples, after.window.span_ms), (61, 595_000));
    assert_eq!(cpu(&after.window), (Some(0.0), Some(0.0), Some(0.0)));
    assert_eq!(rss(&after.window), (100, 100, 100, Some(0)));
    assert_eq!((after.points[0].offset_ms, after.points[0].cpu_percent), (0, None));
    assert_eq!(after.points.last().unwrap().offset_ms, 595_000);
    assert_eq!(
        (after.day.samples, after.day.rss_peak_bytes, after.day.cpu_peak_percent),
        (62, 1000, Some(200.0))
    );
}

#[test]
fn daily_cutoff_removes_partial_minutes_and_reweights_valid_intervals() {
    let mut history = History::default();
    let start = Instant::now();
    let mut day = |s, cpu_seconds: u64, rss| history.record(start + Duration::from_secs(s), cpu_seconds * SECOND, rss).day;
    day(0, 0, 1000);
    day(55, 10, 1000);
    day(60, 30, 10); // The 400% peak belongs to the expiring minute.
    day(65, 40, 20);
    day(80, 40, 30);
    day(120, 70, 40);
    day(130, 75, 50);
    let at = day(DAY, 200, 60);
    assert_eq!((at.samples, at.span_ms), (8, DAY * 1000));
    assert_eq!(cpu(&at), (Some(0.0), Some(100.0), Some(400.0)));
    assert_eq!(rss(&at), (10, 276, 1000, Some(-940)));

    let after = day(DAY + 5, 205, 70);
    assert_eq!((after.samples, after.span_ms), (7, (DAY - 55) * 1000));
    assert_eq!(rss(&after), (10, 40, 70, Some(60)));
    // 20 seconds of CPU over 35 seconds of valid intervals, across three buckets.
    assert_eq!(cpu(&after), (Some(0.0), Some(20.0 / 35.0 * 100.0), Some(200.0)));
    assert_eq!(day(DAY + 60, 300, 80).span_ms, DAY * 1000);
    let next = day(DAY + 65, 305, 90);
    assert_eq!(cpu(&next), (Some(50.0), Some(75.0), Some(100.0)));
    assert_eq!(rss(&next), (40, 65, 90, Some(50)));
    let empty = day(3 * DAY, 400, 100);
    assert_eq!((empty.samples, empty.span_ms, cpu(&empty)), (1, 0, (None, None, None)));
}

#[test]
fn dense_readings_are_capped_and_nonincreasing_time_resets_both_windows() {
    let mut history = History::default();
    let start = Instant::now();
    for n in 0..500 {
        history.record(start + Duration::from_millis(n), n, u64::MAX);
    }
    let dense = history.record(start + Duration::from_millis(500), 500, u64::MAX);
    assert_eq!((dense.points.len(), dense.window.samples, dense.day.samples), (121, 121, 501));
    assert_eq!((dense.window.rss_avg_bytes, dense.day.rss_avg_bytes), (u64::MAX, u64::MAX));
    for ms in [500, 499] {
        let reset = history.record(start + Duration::from_millis(ms), 600, 0);
        assert_eq!(
            (reset.cpu_percent, reset.window.samples, reset.day.samples, reset.day.rss_peak_bytes),
            (None, 1, 1, 0)
        );
    }
}

#[test]
fn simulated_25_hours_reuses_bounded_storage_after_one_day() {
    let mut history = History::default();
    let start = Instant::now();
    assert_eq!(SAMPLE_INTERVAL, Duration::from_secs(5));
    let mut record = |s| {
        let report = history.record(start + Duration::from_secs(s), s * SECOND, 100 + s);
        (report, history.storage())
    };
    for s in (0..DAY).step_by(5) {
        record(s);
    }
    let (_, full) = record(DAY);
    for s in (DAY + 5..DAY + 3600).step_by(5) {
        let (report, (points, minutes, bytes)) = record(s);
        assert_eq!((points, bytes), (121, full.2));
        assert!((1440..=1441).contains(&minutes));
        assert_eq!(report.day.span_ms, (DAY - (60 - s % 60) % 60) * 1000);
    }
    let (report, (points, minutes, bytes)) = record(DAY + 3600);
    assert_eq!((points, minutes, bytes), full);
    assert_eq!((points, minutes, report.day.samples), (121, 1441, 17_281));
    assert_eq!(cpu(&report.day), (Some(100.0), Some(100.0), Some(100.0)));
    assert_eq!(rss(&report.day), (3700, 46_900, 90_100, Some(86_400)));
    let plot_bytes = std::mem::size_of_val(report.points.as_ref());
    println!("25h simulation at 5s per sample: points={points} minutes={minutes} history_bytes={bytes} published_point_bytes={plot_bytes}");
}
