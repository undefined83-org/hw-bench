//! Processor tests: five small jobs, each a different kind of work, run for a fixed time.
//! The score is the geometric mean of their speeds against fixed reference speeds, times 1000.
//! Changing a job or a reference changes the score, so it needs a new SCORE_VERSION.

use std::hint::black_box;
use std::sync::Barrier;
use std::thread;
use std::time::{Duration, Instant};

pub const SCORE_VERSION: u32 = 1;

/// The five jobs. Each `step` is well under 2 ms on any current processor, so a job stops on time.
pub const JOBS: [Job; 5] = [
    Job { reference: REFERENCE[0], make: || Box::new(Hash::new()) },
    Job { reference: REFERENCE[1], make: || Box::new(Sort::new()) },
    Job { reference: REFERENCE[2], make: || Box::new(Matrix::new()) },
    Job { reference: REFERENCE[3], make: || Box::new(Compress::new()) },
    Job { reference: REFERENCE[4], make: || Box::new(Queens) },
];

/// Steps a second of one core that count as 1000 points. Set so that one dedicated core of a Hetzner CCX13 (AMD
/// EPYC-Milan, 1 January 2027) scores about 1000. Only their product counts, so each is not that core's own speed.
const REFERENCE: [f64; 5] = [16_000.0, 8_000.0, 10_700.0, 8_000.0, 5_340.0];

pub struct Job {
    reference: f64,
    make: fn() -> Box<dyn Work>,
}

pub trait Work {
    fn step(&mut self) -> u64;
}

/// Steps a second of `threads` copies of a job, all started together.
pub fn speed(job: &Job, threads: usize, time: Duration) -> f64 {
    let gate = Barrier::new(threads);
    thread::scope(|s| {
        let runs: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut work = (job.make)();
                    black_box(work.step());
                    gate.wait();
                    let start = Instant::now();
                    let mut steps = 0u64;
                    while start.elapsed() < time {
                        black_box(work.step());
                        steps += 1;
                    }
                    steps as f64 / start.elapsed().as_secs_f64()
                })
            })
            .collect();
        runs.into_iter().map(|r| r.join().unwrap_or(0.0)).sum()
    })
}

/// All five jobs, `time` each, as one score.
pub fn score(threads: usize, time: Duration) -> f64 {
    let product: f64 = JOBS.iter().map(|j| speed(j, threads, time) / j.reference).product();
    1000.0 * product.powf(1.0 / JOBS.len() as f64)
}

/// The same numbers on every machine and every run.
pub struct Numbers(u64);
impl Numbers {
    pub fn new(seed: u64) -> Self {
        Numbers(seed | 1)
    }
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// SHA-256 of 32 KiB, in plain code: no processor gets to use its own hashing instruction.
struct Hash {
    data: Vec<u8>,
}
impl Hash {
    fn new() -> Self {
        let mut n = Numbers::new(1);
        Hash { data: (0..32 * 1024).map(|_| n.next() as u8).collect() }
    }
}
impl Work for Hash {
    fn step(&mut self) -> u64 {
        let d = sha256(&self.data);
        self.data[0] = self.data[0].wrapping_add(d[0]);
        u64::from(d[1])
    }
}

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be,
    0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa,
    0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85,
    0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3,
    0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f,
    0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut tail = data[data.len() / 64 * 64..].to_vec();
    tail.push(0x80);
    while tail.len() % 64 != 56 {
        tail.push(0);
    }
    tail.extend_from_slice(&(data.len() as u64 * 8).to_be_bytes());
    for block in data.chunks_exact(64).chain(tail.chunks_exact(64)) {
        let mut w = [0u32; 64];
        for (i, b) in block.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        }
        for i in 16..64 {
            let a = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let b = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(a).wrapping_add(w[i - 7]).wrapping_add(b);
        }
        let mut v = h;
        for i in 0..64 {
            let e = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(e).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let a = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            v = [t1.wrapping_add(a).wrapping_add(maj), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for (x, y) in h.iter_mut().zip(v) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0u8; 32];
    for (o, x) in out.chunks_exact_mut(4).zip(h) {
        o.copy_from_slice(&x.to_be_bytes());
    }
    out
}

/// Sorts 8,192 numbers by halves, with no help from the standard library, whose sort changes between versions.
struct Sort {
    n: Numbers,
    a: Vec<u64>,
    b: Vec<u64>,
}
impl Sort {
    fn new() -> Self {
        Sort { n: Numbers::new(2), a: vec![0; 8192], b: vec![0; 8192] }
    }
}
impl Work for Sort {
    fn step(&mut self) -> u64 {
        for x in &mut self.a {
            *x = self.n.next();
        }
        merge_sort(&mut self.a, &mut self.b);
        self.a[4096]
    }
}
fn merge_sort(a: &mut Vec<u64>, b: &mut Vec<u64>) {
    let n = a.len();
    let mut width = 1;
    while width < n {
        for lo in (0..n).step_by(2 * width) {
            let mid = (lo + width).min(n);
            let hi = (lo + 2 * width).min(n);
            let (mut i, mut j) = (lo, mid);
            for out in &mut b[lo..hi] {
                if i < mid && (j >= hi || a[i] <= a[j]) {
                    *out = a[i];
                    i += 1;
                } else {
                    *out = a[j];
                    j += 1;
                }
            }
        }
        std::mem::swap(a, b);
        width *= 2;
    }
}

/// Multiplies two matrices of 96 by 96 decimal numbers.
const SIDE: usize = 96;
struct Matrix {
    a: Vec<f64>,
    b: Vec<f64>,
    c: Vec<f64>,
}
impl Matrix {
    fn new() -> Self {
        let mut n = Numbers::new(3);
        let mut fill = || (0..SIDE * SIDE).map(|_| (n.next() % 1000) as f64 / 1000.0).collect::<Vec<_>>();
        Matrix { a: fill(), b: fill(), c: vec![0.0; SIDE * SIDE] }
    }
}
impl Work for Matrix {
    fn step(&mut self) -> u64 {
        self.c.fill(0.0);
        for (row, out) in self.a.chunks_exact(SIDE).zip(self.c.chunks_exact_mut(SIDE)) {
            for (x, line) in row.iter().zip(self.b.chunks_exact(SIDE)) {
                for (o, y) in out.iter_mut().zip(line) {
                    *o += x * y;
                }
            }
        }
        self.a[0] = self.c[0] % 1.0;
        self.c[SIDE].to_bits()
    }
}

/// Finds repeats in 64 KiB of text, the way zip and gzip do.
struct Compress {
    text: Vec<u8>,
    seen: Vec<u32>,
    out: Vec<u8>,
}
impl Compress {
    fn new() -> Self {
        const WORDS: [&str; 16] = [
            "server ", "price ", "region ", "the ", "and ", "disk ", "network ", "of ", "a ", "memory ", "month ", "in ", "core ",
            "traffic ", "\n", "cloud ",
        ];
        let mut n = Numbers::new(4);
        let mut text = Vec::with_capacity(70_000);
        while text.len() < 65_536 {
            let x = n.next();
            text.extend_from_slice(WORDS[(x >> 8) as usize % 16].as_bytes());
            if x % 7 == 0 {
                text.extend_from_slice(((x >> 20) % 100_000).to_string().as_bytes());
            }
        }
        text.truncate(65_536);
        Compress { text, seen: vec![0; 1 << 13], out: Vec::with_capacity(70_000) }
    }
}
impl Work for Compress {
    fn step(&mut self) -> u64 {
        compress(&self.text, &mut self.seen, &mut self.out);
        self.out.len() as u64
    }
}
/// Writes each run as the number of new bytes, those bytes, the distance back and the length, close to the LZ4 format.
fn compress(text: &[u8], seen: &mut [u32], out: &mut Vec<u8>) {
    seen.fill(u32::MAX);
    out.clear();
    let word = |i: usize| u32::from_le_bytes([text[i], text[i + 1], text[i + 2], text[i + 3]]);
    let (mut i, mut from) = (0, 0);
    while i + 4 <= text.len() {
        let w = word(i);
        let slot = (w.wrapping_mul(2_654_435_761) >> 19) as usize;
        let at = seen[slot] as usize;
        seen[slot] = i as u32;
        if at < i && i - at < 65_536 && word(at) == w {
            let mut len = 4;
            while i + len < text.len() && len < 255 && text[at + len] == text[i + len] {
                len += 1;
            }
            emit(out, &text[from..i], i - at, len);
            i += len;
            from = i;
        } else {
            i += 1;
        }
    }
    emit(out, &text[from..], 0, 0);
}
fn emit(out: &mut Vec<u8>, fresh: &[u8], back: usize, len: usize) {
    let (whole, rest) = fresh.split_at(fresh.len() / 255 * 255);
    for part in whole.chunks_exact(255) {
        out.push(255);
        out.extend_from_slice(part);
        out.extend_from_slice(&[0, 0, 0]);
    }
    out.push(rest.len() as u8);
    out.extend_from_slice(rest);
    out.extend_from_slice(&(back as u16).to_le_bytes());
    out.push(len as u8);
}

/// Counts the ways to put 9 queens on a 9 by 9 board: branches and whole numbers, hardly any memory.
struct Queens;
impl Work for Queens {
    fn step(&mut self) -> u64 {
        queens(black_box(9), 0, 0, 0)
    }
}
fn queens(size: u32, columns: u32, left: u32, right: u32) -> u64 {
    let all = (1u32 << size) - 1;
    if columns == all {
        return 1;
    }
    let mut free = all & !(columns | left | right);
    let mut found = 0;
    while free != 0 {
        let bit = free & free.wrapping_neg();
        free ^= bit;
        found += queens(size, columns | bit, (left | bit) << 1, (right | bit) >> 1);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_like_sha256() {
        let hex = |d: [u8; 32]| d.iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(hex(sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(hex(sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    }

    #[test]
    fn sorts() {
        for len in [0, 1, 2, 5, 1000, 8192] {
            let mut n = Numbers::new(9);
            let mut a: Vec<u64> = (0..len).map(|_| n.next() % 500).collect();
            let mut want = a.clone();
            want.sort();
            let mut b = a.clone();
            merge_sort(&mut a, &mut b);
            assert_eq!(a, want);
        }
    }

    #[test]
    fn compresses_without_losing_a_byte() {
        let c = Compress::new();
        let (mut seen, mut out) = (c.seen.clone(), Vec::new());
        compress(&c.text, &mut seen, &mut out);
        assert!(out.len() < c.text.len() * 2 / 3, "{} bytes", out.len());
        let (mut text, mut i) = (Vec::new(), 0);
        while i < out.len() {
            let fresh = usize::from(out[i]);
            i += 1;
            text.extend_from_slice(&out[i..i + fresh]);
            i += fresh;
            let back = u16::from_le_bytes([out[i], out[i + 1]]) as usize;
            let len = usize::from(out[i + 2]);
            i += 3;
            for _ in 0..len {
                text.push(text[text.len() - back]);
            }
        }
        assert!(text == c.text);
    }

    #[test]
    fn counts_queens() {
        assert_eq!([queens(6, 0, 0, 0), queens(8, 0, 0, 0), queens(9, 0, 0, 0)], [4, 92, 352]);
    }

    #[test]
    fn every_step_is_short() {
        for (i, job) in JOBS.iter().enumerate() {
            // The fastest of many: a busy test machine delays some steps, never all of them.
            let mut work = (job.make)();
            let quickest = (0..20).map(|_| {
                let start = Instant::now();
                black_box(work.step());
                start.elapsed()
            });
            assert!(quickest.min().unwrap() < Duration::from_millis(50), "job {i}");
        }
    }
}
