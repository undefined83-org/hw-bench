//! What the machine says about itself, read from /proc and /sys. Nothing here asks the network, and neither the host
//! name nor an address is read. Unknown is None.

use std::fs::read_to_string;
use std::path::Path;
use std::process::Command;

pub struct System {
    pub cpu: Option<String>,
    pub threads: usize,
    pub memory: Option<u64>,
    pub free_memory: Option<u64>,
    /// Who made the (virtual) machine, such as "Hetzner", only to suggest the provider.
    pub vendor: Option<String>,
}

pub fn system() -> System {
    let info = read_to_string("/proc/cpuinfo").unwrap_or_default();
    let mem = read_to_string("/proc/meminfo").unwrap_or_default();
    System {
        cpu: field(&info, "model name").or_else(mac_cpu),
        threads: std::thread::available_parallelism().map_or(1, usize::from),
        memory: kib(&mem, "MemTotal"),
        free_memory: kib(&mem, "MemAvailable"),
        vendor: read_to_string("/sys/class/dmi/id/sys_vendor").ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
    }
}

fn field(text: &str, name: &str) -> Option<String> {
    let line = text.lines().find(|l| l.split(':').next().is_some_and(|k| k.trim() == name))?;
    Some(line.split_once(':')?.1.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|s| !s.is_empty())
}

fn kib(text: &str, name: &str) -> Option<u64> {
    field(text, name)?.split(' ').next()?.parse::<u64>().ok().map(|k| k * 1024)
}

fn mac_cpu() -> Option<String> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let out = Command::new("/usr/sbin/sysctl").args(["-n", "machdep.cpu.brand_string"]).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|s| !s.is_empty())
}

/// Free bytes on the disk that holds `dir`, as `df` says.
pub fn free_disk(dir: &Path) -> Option<u64> {
    let out = Command::new("df").arg("-Pk").arg(dir).output().ok()?;
    df_free(&String::from_utf8_lossy(&out.stdout))
}
fn df_free(text: &str) -> Option<u64> {
    let line = text.lines().nth(1)?;
    // The name of the disk may hold spaces, so count from the "%" column.
    let words: Vec<&str> = line.split_whitespace().collect();
    let percent = words.iter().position(|w| w.len() > 1 && w.ends_with('%') && w[..w.len() - 1].bytes().all(|b| b.is_ascii_digit()))?;
    words.get(percent.checked_sub(1)?)?.parse::<u64>().ok().map(|k| k * 1024)
}

/// Processor time so far: all of it, and the part the host gave to somebody else ("steal").
#[derive(Clone, Copy)]
pub struct Ticks {
    total: u64,
    stolen: u64,
}
pub fn ticks() -> Option<Ticks> {
    parse_ticks(&read_to_string("/proc/stat").ok()?)
}
fn parse_ticks(text: &str) -> Option<Ticks> {
    let first = text.lines().next()?.strip_prefix("cpu ")?;
    // user nice system idle iowait irq softirq steal; the two guest columns after them are already in user and nice.
    let n: Vec<u64> = first.split_whitespace().take(8).map_while(|x| x.parse().ok()).collect();
    (n.len() == 8).then(|| Ticks { total: n.iter().sum(), stolen: n[7] })
}
/// Percent of the processor time since `before` that the host gave to other servers.
pub fn steal_since(before: Option<Ticks>) -> Option<f64> {
    let (a, b) = (before?, ticks()?);
    share(a, b)
}
fn share(a: Ticks, b: Ticks) -> Option<f64> {
    let all = b.total.checked_sub(a.total).filter(|t| *t > 0)?;
    Some(b.stolen.saturating_sub(a.stolen) as f64 * 100.0 / all as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_processor_and_memory() {
        let info = "processor\t: 0\nmodel name\t: AMD EPYC-Milan   Processor\nflags\t: a b\n";
        assert_eq!(field(info, "model name").as_deref(), Some("AMD EPYC-Milan Processor"));
        assert_eq!(field("processor\t: 0\n", "model name"), None);
        assert_eq!(kib("MemTotal:        3911288 kB\n", "MemTotal"), Some(3_911_288 * 1024));
    }

    #[test]
    fn reads_free_disk_space() {
        let df = "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/my disk 100 40 60 40% /data\n";
        assert_eq!(df_free(df), Some(60 * 1024));
        assert_eq!(df_free("df: nowhere\n"), None);
    }

    #[test]
    fn steal_is_a_share_of_all_time() {
        let a = parse_ticks("cpu  100 0 100 700 50 0 0 50 9 9\ncpu0 1\n").unwrap();
        let b = parse_ticks("cpu  200 0 200 1400 50 0 0 150 9 9\ncpu0 1\n").unwrap();
        assert_eq!(share(a, b), Some(10.0));
        assert_eq!(share(a, a), None);
        assert!(parse_ticks("intr 1\n").is_none());
    }
}
