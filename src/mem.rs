//! Memory: how fast it is copied, and how long one read from a random place takes.

use crate::cpu::Numbers;
use std::hint::black_box;
use std::time::{Duration, Instant};

/// GB copied a second by one core, between two blocks far larger than any cache share. None without the memory for it.
pub fn copy_gb_s(time: Duration, free: Option<u64>) -> Option<f64> {
    const SIZE: usize = 128 << 20;
    if free.is_some_and(|f| f < 3 * SIZE as u64) {
        return None;
    }
    let (from, mut to) = (vec![1u8; SIZE], vec![2u8; SIZE]);
    let start = Instant::now();
    let mut copies = 0u64;
    while start.elapsed() < time {
        to.copy_from_slice(black_box(&from));
        black_box(&mut to);
        copies += 1;
    }
    Some(copies as f64 * SIZE as f64 / 1e9 / start.elapsed().as_secs_f64())
}

/// Nanoseconds for one read that the processor can't predict, in a block of 64 MiB.
pub fn latency_ns(time: Duration, free: Option<u64>) -> Option<f64> {
    const SLOTS: usize = (64 << 20) / 64;
    if free.is_some_and(|f| f < 3 * (64 << 20)) {
        return None;
    }
    // One slot per cache line; each names the next, and together they form a single ring.
    let mut ring = vec![[0u32; 16]; SLOTS];
    let mut order: Vec<u32> = (0..SLOTS as u32).collect();
    let mut n = Numbers::new(5);
    for i in (1..SLOTS).rev() {
        order.swap(i, n.next() as usize % (i + 1));
    }
    for i in 0..SLOTS {
        ring[order[i] as usize][0] = order[(i + 1) % SLOTS];
    }
    let (mut at, mut reads) = (0u32, 0u64);
    let start = Instant::now();
    while start.elapsed() < time {
        for _ in 0..10_000 {
            at = ring[at as usize][0];
        }
        reads += 10_000;
    }
    black_box(at);
    Some(start.elapsed().as_nanos() as f64 / reads as f64)
}
