//! Bounded, session-only readings from the live monitoring stream.
use crate::state::DeviceState;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

pub(super) const WINDOW: Duration = Duration::from_secs(15 * 60);
const MAX_SAMPLES: usize = 1800;
const MAX_GAP: Duration = Duration::from_secs(5);

#[derive(Clone, Copy)]
pub(super) struct Sample {
    pub at: Instant,
    pub cpu: i32,
    pub system: i32,
    pub fan_cpu: i32,
    pub fan_gpu: i32,
    pub connected: bool,
}

#[derive(Default)]
pub(super) struct History {
    samples: VecDeque<Sample>,
    interrupted: bool,
}

impl History {
    pub fn interrupt(&mut self) {
        self.interrupted = true;
    }
    pub fn push(&mut self, at: Instant, state: &DeviceState) {
        let (Some(cpu), Some(system), Some(fan_cpu), Some(fan_gpu)) = (
            state.cpu_temp,
            state.system_temp,
            state.cpu_rpm,
            state.gpu_rpm,
        ) else {
            self.interrupt();
            return;
        };
        let connected = !self.interrupted
            && self.samples.back().is_some_and(|last| {
                at.checked_duration_since(last.at)
                    .is_some_and(|gap| gap <= MAX_GAP)
            });
        self.samples.push_back(Sample {
            at,
            cpu,
            system,
            fan_cpu,
            fan_gpu,
            connected,
        });
        self.interrupted = false;
        self.prune(at);
        while self.samples.len() > MAX_SAMPLES {
            self.samples.pop_front();
        }
    }
    pub fn prune(&mut self, now: Instant) {
        while self.samples.front().is_some_and(|sample| {
            now.checked_duration_since(sample.at)
                .is_some_and(|age| age > WINDOW)
        }) {
            self.samples.pop_front();
        }
    }
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Sample> {
        self.samples.iter()
    }
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> DeviceState {
        DeviceState {
            cpu_temp: Some(50),
            system_temp: Some(35),
            cpu_rpm: Some(0),
            gpu_rpm: Some(2000),
            ..Default::default()
        }
    }
    #[test]
    fn zero_is_valid_and_outages_break_lines() {
        let now = Instant::now();
        let mut history = History::default();
        history.push(now, &sample());
        history.push(now + Duration::from_secs(1), &sample());
        history.interrupt();
        history.push(now + Duration::from_secs(2), &sample());
        let rows: Vec<_> = history.iter().collect();
        assert_eq!(rows[0].fan_cpu, 0);
        assert!(!rows[0].connected);
        assert!(rows[1].connected);
        assert!(!rows[2].connected);
    }
    #[test]
    fn expiry_and_bursts_are_bounded() {
        let now = Instant::now();
        let mut history = History::default();
        for _ in 0..MAX_SAMPLES + 3 {
            history.push(now, &sample());
        }
        assert_eq!(history.iter().count(), MAX_SAMPLES);
        history.prune(now + WINDOW);
        assert!(!history.is_empty());
        history.prune(now + WINDOW + Duration::from_secs(1));
        assert!(history.is_empty());
    }
    #[test]
    fn long_gaps_do_not_connect() {
        let now = Instant::now();
        let mut history = History::default();
        history.push(now, &sample());
        history.push(now + Duration::from_secs(6), &sample());
        assert!(!history.iter().last().expect("second reading").connected);
    }
}
