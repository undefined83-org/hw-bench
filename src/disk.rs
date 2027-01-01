//! Disk: random 4 KB reads and writes (half and half, 64 at a time), 1 MB reads and writes, and how long a database
//! waits for one write to be safe. The system's own cache is left out (O_DIRECT) where the file system allows it.

use crate::cpu::Numbers;
use std::alloc::{alloc_zeroed, dealloc, Layout};
use std::fs::{File, OpenOptions};
use std::io::{Error, ErrorKind, Result, Write};
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Barrier;
use std::thread;
use std::time::{Duration, Instant};

#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "x86")))]
const O_DIRECT: i32 = 0x4000;
#[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
const O_DIRECT: i32 = 0x10000;
#[cfg(not(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "x86", target_arch = "aarch64", target_arch = "arm"))))]
const O_DIRECT: i32 = 0;

pub struct Disk {
    /// Reads and writes of 4 KB a second, together.
    pub iops4k: f64,
    /// MB read and written a second in blocks of 1 MB, together.
    pub mbps1m: f64,
    /// Milliseconds until a 4 KB write is safe on disk: the middle one, and the one only 1 in 100 exceeds.
    pub sync_ms: f64,
    pub sync_ms_p99: f64,
    /// False where the file system refused O_DIRECT, so the figures include the system's cache.
    pub direct: bool,
}

/// The test file, removed again whatever happens.
pub struct TestFile {
    path: PathBuf,
    size: u64,
    direct: bool,
}
impl Drop for TestFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

impl TestFile {
    /// Writes a new file of `size` bytes in `dir`, or as much of it as the disk takes in `time`, at least 64 MiB.
    /// Random data, so a disk that compresses gains nothing.
    pub fn create(dir: &Path, size: u64, time: Duration) -> Result<Self> {
        let path = dir.join(format!(".hw-bench-{}", std::process::id()));
        let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path)?;
        let mut made = TestFile { path, size: 0, direct: false };
        let mut n = Numbers::new(6);
        let mut block = vec![0u8; 1 << 20];
        let start = Instant::now();
        while made.size < size && (made.size < 64 << 20 || start.elapsed() < time) {
            fill(&mut block, &mut n);
            file.write_all(&block)?;
            made.size += block.len() as u64;
        }
        file.sync_all()?;
        made.direct = O_DIRECT != 0 && made.open(true).is_ok_and(|f| f.read_exact_at(Block::new(4096).bytes(), 0).is_ok());
        Ok(made)
    }

    fn open(&self, direct: bool) -> Result<File> {
        OpenOptions::new().read(true).write(true).custom_flags(if direct { O_DIRECT } else { 0 }).open(&self.path)
    }

    /// Reads and writes of `block` bytes a second, half of each, `depth` at a time in random places.
    pub fn mixed(&self, block: usize, depth: usize, time: Duration) -> Result<f64> {
        let places = self.size / block as u64;
        let gate = Barrier::new(depth);
        thread::scope(|s| {
            let runs: Vec<_> = (0..depth)
                .map(|t| {
                    let gate = &gate;
                    s.spawn(move || -> Result<f64> {
                        let file = self.open(self.direct);
                        let mut n = Numbers::new(1000 + 7919 * t as u64);
                        let mut b = Block::new(block);
                        fill(b.bytes(), &mut n);
                        gate.wait();
                        let file = file?;
                        let start = Instant::now();
                        let mut done = 0u64;
                        while start.elapsed() < time {
                            let x = n.next();
                            let at = (x >> 8) % places * block as u64;
                            if x & 1 == 0 {
                                file.read_exact_at(b.bytes(), at)?;
                            } else {
                                file.write_all_at(b.bytes(), at)?;
                            }
                            done += 1;
                        }
                        Ok(done as f64 / start.elapsed().as_secs_f64())
                    })
                })
                .collect();
            runs.into_iter().map(|r| r.join().unwrap_or_else(|_| Err(Error::from(ErrorKind::Other)))).sum()
        })
    }

    /// The middle and the 99th percentile of the time one 4 KB write takes to be safe, in milliseconds.
    pub fn sync(&self, time: Duration) -> Result<(f64, f64)> {
        let file = self.open(false)?;
        let mut n = Numbers::new(7);
        let mut b = vec![0u8; 4096];
        let mut took = Vec::new();
        let start = Instant::now();
        while start.elapsed() < time || took.len() < 10 {
            fill(&mut b, &mut n);
            let at = n.next() % (self.size / 4096) * 4096;
            let t = Instant::now();
            file.write_all_at(&b, at)?;
            file.sync_data()?;
            took.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        took.sort_by(f64::total_cmp);
        Ok((crate::stats::percentile(&took, 50.0), crate::stats::percentile(&took, 99.0)))
    }

    pub fn measure(&self, time: Duration) -> Result<Disk> {
        let iops4k = self.mixed(4096, 64, time * 2)?;
        let mbps1m = self.mixed(1 << 20, 8, time)? * (1 << 20) as f64 / 1e6;
        let (sync_ms, sync_ms_p99) = self.sync(time)?;
        Ok(Disk { iops4k, mbps1m, sync_ms, sync_ms_p99, direct: self.direct })
    }
}

fn fill(b: &mut [u8], n: &mut Numbers) {
    for c in b.chunks_exact_mut(8) {
        c.copy_from_slice(&n.next().to_le_bytes());
    }
}

/// Memory that starts at a multiple of 4096, which O_DIRECT asks for.
struct Block {
    at: *mut u8,
    layout: Layout,
}
impl Block {
    fn new(size: usize) -> Self {
        let layout = Layout::from_size_align(size, 4096).expect("a block size");
        // SAFETY: the size is never 0, and the result is checked before it is used.
        let at = unsafe { alloc_zeroed(layout) };
        assert!(!at.is_null(), "no memory for the disk test");
        Block { at, layout }
    }
    fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: `at` points to `size` bytes, set to 0 and owned by this block alone.
        unsafe { std::slice::from_raw_parts_mut(self.at, self.layout.size()) }
    }
}
impl Drop for Block {
    fn drop(&mut self) {
        // SAFETY: allocated in `new` with the same layout, and freed only here.
        unsafe { dealloc(self.at, self.layout) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_and_leaves_no_file() {
        let dir = std::env::temp_dir().join(format!("hw-bench-test-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let file = TestFile::create(&dir, 4 << 20, Duration::from_secs(5)).unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let d = file.measure(Duration::from_millis(30)).unwrap();
        assert!(d.iops4k > 0.0 && d.mbps1m > 0.0 && d.sync_ms > 0.0 && d.sync_ms_p99 >= d.sync_ms);
        drop(file);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir(&dir).unwrap();
    }
}
