//! The long test: all cores busy without a break, one score every ten seconds. A shared server that is fast for a
//! minute can slow down later, when its burst credit is gone or its neighbours wake up.

use crate::cpu;
use crate::stats::percentile;
use crate::sys;
use std::time::{Duration, Instant};

pub struct Window {
    pub score: f64,
    pub steal: Option<f64>,
}

pub struct Soak {
    pub windows: usize,
    /// The middle score of the first tenth of the time and of the last.
    pub first: f64,
    pub last: f64,
    pub median: f64,
    /// One window in twenty was at or under this.
    pub low: f64,
    pub steal: Option<f64>,
}

pub fn run(threads: usize, time: Duration, window: Duration, mut each: impl FnMut(usize, &Window)) -> Vec<Window> {
    let start = Instant::now();
    let mut all = Vec::new();
    while start.elapsed() < time {
        let before = sys::ticks();
        let score = cpu::score(threads, window / cpu::JOBS.len() as u32);
        let w = Window { score, steal: sys::steal_since(before) };
        each(all.len(), &w);
        all.push(w);
    }
    all
}

pub fn sum_up(all: &[Window]) -> Soak {
    let sorted = |part: &[Window]| {
        let mut v: Vec<f64> = part.iter().map(|w| w.score).collect();
        v.sort_by(f64::total_cmp);
        v
    };
    let tenth = (all.len() / 10).max(1).min(all.len());
    let whole = sorted(all);
    let steals: Vec<f64> = all.iter().filter_map(|w| w.steal).collect();
    Soak {
        windows: all.len(),
        first: percentile(&sorted(&all[..tenth]), 50.0),
        last: percentile(&sorted(&all[all.len() - tenth..]), 50.0),
        median: percentile(&whole, 50.0),
        low: percentile(&whole, 5.0),
        steal: (!steals.is_empty()).then(|| steals.iter().sum::<f64>() / steals.len() as f64),
    }
}

impl Soak {
    /// How many percent slower the end was than the start, and the slow moments than the middle; never under 0.
    pub fn slower(&self) -> f64 {
        drop_from(self.first, self.last)
    }
    pub fn dips(&self) -> f64 {
        drop_from(self.median, self.low)
    }
    pub fn verdict(&self) -> String {
        match (self.slower(), self.dips()) {
            (s, _) if s >= 10.0 => format!("It slowed down: {s:.0}% slower at the end than at the start."),
            (_, d) if d >= 10.0 => format!("It is uneven: in its slow moments it lost {d:.0}% of its speed."),
            _ => "It held its speed.".to_string(),
        }
    }
}
fn drop_from(a: f64, b: f64) -> f64 {
    if a > 0.0 {
        ((a - b) / a * 100.0).max(0.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn soak(scores: impl IntoIterator<Item = f64>) -> Soak {
        sum_up(&scores.into_iter().map(|score| Window { score, steal: None }).collect::<Vec<_>>())
    }

    #[test]
    fn a_steady_server() {
        let s = soak((0..100).map(|i| 1000.0 + f64::from(i % 3)));
        assert_eq!((s.verdict().as_str(), s.steal), ("It held its speed.", None));
    }

    #[test]
    fn a_server_that_runs_out_of_credit() {
        let s = soak((0..100).map(|i| if i < 60 { 1000.0 } else { 300.0 }));
        assert_eq!(s.verdict(), "It slowed down: 70% slower at the end than at the start.");
    }

    #[test]
    fn a_server_with_busy_neighbours() {
        let s = soak((0..100).map(|i| if i % 10 == 5 { 600.0 } else { 1000.0 }));
        assert_eq!(s.verdict(), "It is uneven: in its slow moments it lost 40% of its speed.");
    }

    #[test]
    fn one_window_is_enough() {
        assert_eq!(soak([500.0]).verdict(), "It held its speed.");
    }
}
