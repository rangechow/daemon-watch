//! Publish readings only while the originally observed instance is still current.

use super::history::{History, MAX_SAMPLE_AGE, SAMPLE_INTERVAL};
use super::{ProcessPoint, ProcessWindow};
use crate::app::{Live, M, Observation};
use crate::platform::{OsIdentity, ProcessSample, sample_process};
use crate::store::model::{InstanceRecord, ServiceRecord};
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Debug, Serialize)]
pub struct ProcessMetrics {
    pub instance_id: String,
    pub pid: i32,
    pub name: String,
    pub uid: u32,
    /// One CPU core at full utilization is 100%; multithreaded processes can exceed it.
    pub cpu_percent: Option<f64>,
    pub rss_bytes: u64,
    pub uptime_ms: u64,
    pub sampled_at_ms: i64,
    pub sample_interval_secs: u64,
    pub window: ProcessWindow,
    pub day: ProcessWindow,
    /// Only sent on request for the service being inspected.
    #[serde(skip)]
    pub points: Arc<[ProcessPoint]>,
    #[serde(skip)]
    pub service_uid: String,
    #[serde(skip)]
    pub instance_generation: u64,
}

fn observed_instance<'a>(record: &'a ServiceRecord, obs: &Observation) -> Option<&'a InstanceRecord> {
    record
        .instance
        .as_ref()
        .filter(|i| record.included && obs.liveness == Live::Alive && obs.instance_id.as_ref() == Some(&i.instance_id) && obs.pid == Some(i.pid))
}

impl ProcessMetrics {
    pub(crate) fn is_fresh(sampled_at_ms: i64, now_ms: i64, interval_secs: u64) -> bool {
        // Managers prior to 1.3 sampled once per second.
        let max_age = if interval_secs == 1 { Duration::from_secs(3) } else { MAX_SAMPLE_AGE };
        (0..=max_age.as_millis() as i64).contains(&now_ms.saturating_sub(sampled_at_ms))
    }

    pub(in crate::app) fn current(&self, record: &ServiceRecord, obs: &Observation, now_ms: i64) -> bool {
        Self::is_fresh(self.sampled_at_ms, now_ms, self.sample_interval_secs)
            && self.service_uid == record.uid
            && observed_instance(record, obs)
                .is_some_and(|i| self.instance_generation == i.generation && self.instance_id == i.instance_id && self.pid == i.pid && self.uid == i.uid)
    }
}

// A service can be re-included under the same name, and an adapter can reuse an
// instance id. Only continue the history of the exact process sampled last time.
#[derive(Clone, PartialEq, Eq)]
struct Target {
    service_uid: String,
    generation: u64,
    instance_id: String,
    pid: i32,
    uid: u32,
    identity: OsIdentity,
}

impl Target {
    fn observed(record: &ServiceRecord, obs: &Observation) -> Option<Self> {
        let instance = observed_instance(record, obs)?;
        Some(Self {
            service_uid: record.uid.clone(),
            generation: instance.generation,
            instance_id: instance.instance_id.clone(),
            pid: instance.pid,
            uid: instance.uid,
            identity: instance.os_identity.clone(),
        })
    }

    fn record(&self, sample: ProcessSample, previous: Option<(Self, History)>) -> Option<(History, ProcessMetrics)> {
        if sample.uid != self.uid || sample.pid != self.pid || sample.identity != self.identity {
            return None;
        }
        let mut history = previous.filter(|(old, _)| old == self).map(|(_, h)| h).unwrap_or_default();
        let report = history.record(sample.at, sample.cpu_time_ns, sample.rss_bytes);
        let metrics = ProcessMetrics {
            service_uid: self.service_uid.clone(),
            instance_generation: self.generation,
            instance_id: self.instance_id.clone(),
            pid: sample.pid,
            name: sample.name,
            uid: sample.uid,
            cpu_percent: report.cpu_percent,
            rss_bytes: sample.rss_bytes,
            uptime_ms: sample.uptime_ms,
            sampled_at_ms: sample.sampled_at_ms,
            sample_interval_secs: SAMPLE_INTERVAL.as_secs(),
            window: report.window,
            day: report.day,
            points: report.points,
        };
        Some((history, metrics))
    }
}

pub(in crate::app) fn spawn_sampler(m: &M) {
    let m = m.clone();
    tokio::spawn(async move {
        let mut histories = BTreeMap::<String, (Target, History)>::new();
        // Give startup a chance to confirm services, then sample independently
        // of script checks. A slow round never schedules a catch-up burst.
        let mut delay = Duration::from_secs(1);
        loop {
            tokio::select! {
                _ = m.shutdown.cancelled() => return,
                _ = tokio::time::sleep(delay) => {}
            }
            delay = SAMPLE_INTERVAL;
            let targets: Vec<_> = {
                let c = m.lock();
                c.state
                    .services
                    .iter()
                    .filter_map(|(sid, record)| Some((sid.clone(), Target::observed(record, &c.rt.get(sid)?.obs)?)))
                    .collect()
            };
            // Sample and aggregate outside Core. A failed OS read hides the
            // metrics and breaks CPU differencing without losing the whole day.
            let mut previous = std::mem::take(&mut histories);
            let results = tokio::task::spawn_blocking(move || {
                targets
                    .into_iter()
                    .filter_map(|(sid, target)| {
                        let prior = previous.remove(&sid);
                        match sample_process(target.pid, &target.identity) {
                            Ok(sample) => {
                                let (history, metrics) = target.record(sample, prior)?;
                                Some((sid, target, history, Some(metrics)))
                            }
                            Err(_) => {
                                let (_, mut history) = prior.filter(|(old, _)| old == &target)?;
                                history.interrupt();
                                Some((sid, target, history, None))
                            }
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .await
            .unwrap_or_default();
            let mut c = m.lock();
            for rt in c.rt.values_mut() {
                rt.metrics = None;
            }
            let now = crate::util::now_ms();
            for (sid, target, history, metrics) in results {
                let (Some(record), Some(rt)) = (c.state.services.get(&sid), c.rt.get(&sid)) else {
                    continue;
                };
                if let Some(metrics) = metrics {
                    if !metrics.current(record, &rt.obs, now) || !record.instance.as_ref().is_some_and(|i| i.os_identity == target.identity) {
                        continue;
                    }
                    c.rt(&sid).metrics = Some(metrics);
                    histories.insert(sid, (target, history));
                } else if Target::observed(record, &rt.obs).as_ref() == Some(&target) {
                    histories.insert(sid, (target, history));
                }
            }
            m.notify_view(&mut c);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Mode;
    use crate::store::model::State;
    use std::time::Instant;

    fn sample() -> ProcessSample {
        ProcessSample {
            pid: 42,
            identity: OsIdentity::Linux {
                boot_id: "boot".into(),
                start_ticks: "100".into(),
            },
            uid: 500,
            name: "worker".into(),
            cpu_time_ns: 1_000_000_000,
            rss_bytes: 100,
            uptime_ms: 10_000,
            sampled_at_ms: 100_000,
            at: Instant::now(),
        }
    }

    fn service(sample: &ProcessSample) -> (ServiceRecord, Observation) {
        let mut state = State::new("deployment", "resources", "store");
        let mut service = crate::app::register_service(&mut state, "worker", Mode::Daemon, 3);
        service.instance_generation = 1;
        service.instance = Some(InstanceRecord {
            instance_id: "main".into(),
            generation: 1,
            mode: Mode::Daemon,
            pid: sample.pid,
            pgid: None,
            uid: sample.uid,
            os_identity: sample.identity.clone(),
            members: vec![],
            started_ms: 0,
            origin_operation: None,
            launch_args_digest: None,
            manager_run_id: "run".into(),
            expected_end: None,
        });
        let obs = Observation {
            liveness: Live::Alive,
            instance_id: Some("main".into()),
            pid: Some(sample.pid),
            ..Default::default()
        };
        (service, obs)
    }

    #[test]
    fn cpu_uses_intervals_and_resets_for_new_identity() {
        let before = sample();
        let (service, obs) = service(&before);
        let target = Target::observed(&service, &obs).unwrap();
        let mut after = before.clone();
        after.at += Duration::from_secs(2);
        after.cpu_time_ns += 1_000_000_000;
        after.rss_bytes = 80;
        let previous = || Some((target.clone(), target.record(before.clone(), None).unwrap().0));
        let (_, current) = target.record(after.clone(), previous()).unwrap();
        assert_eq!((current.cpu_percent, current.window.samples), (Some(50.0), 2));
        let mut wrong_uid = after.clone();
        wrong_uid.uid += 1;
        assert!(target.record(wrong_uid, previous()).is_none());

        for next in [
            Target { pid: 43, ..target.clone() },
            Target {
                identity: OsIdentity::Linux {
                    boot_id: "boot".into(),
                    start_ticks: "101".into(),
                },
                ..target.clone()
            },
            Target {
                instance_id: "replacement".into(),
                ..target.clone()
            },
            Target {
                generation: 2,
                ..target.clone()
            },
            Target {
                service_uid: "re-included".into(),
                ..target.clone()
            },
        ] {
            let reading = ProcessSample {
                pid: next.pid,
                identity: next.identity.clone(),
                ..after.clone()
            };
            let (_, current) = next.record(reading, previous()).unwrap();
            assert_eq!((current.cpu_percent, current.window.samples, current.window.rss_peak_bytes), (None, 1, 80));
        }
    }

    #[test]
    fn views_hide_expired_or_replaced_samples_before_the_next_tick() {
        let sample = sample();
        let now = sample.sampled_at_ms;
        let (mut service, mut obs) = service(&sample);
        let (_, metrics) = Target::observed(&service, &obs).unwrap().record(sample, None).unwrap();
        assert!(metrics.current(&service, &obs, now + 15_000));
        assert!(!metrics.current(&service, &obs, now + 15_001));
        obs.liveness = Live::Unknown;
        assert!(!metrics.current(&service, &obs, now));
        obs.liveness = Live::Alive;
        obs.pid = Some(43);
        assert!(!metrics.current(&service, &obs, now));
        obs.pid = Some(42);
        service.instance.as_mut().unwrap().generation += 1;
        assert!(!metrics.current(&service, &obs, now));
    }
}
