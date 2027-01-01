//! vpsmeter: how fast is this server, and does it stay that fast?

mod cpu;
mod disk;
mod mem;
mod net;
mod report;
mod soak;
mod stats;
mod sys;

use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const HELP: &str = "\
vpsmeter: how fast is this server, and does it stay that fast?

  vpsmeter                 test processor, memory, disk and network, in about a minute
  vpsmeter soak [MINUTES]  keep all cores busy and watch for slowdowns (60 minutes unless you say otherwise)

  --no-net                 leave out the network test, which moves up to 1 GB each way
  --no-disk                leave out the disk test, which writes a 1 GB file and removes it
  --dir DIR                test the disk that holds DIR instead of the current folder
  --json                   print the results as JSON only
  --version, --help

Nothing is sent anywhere. The link at the end holds your figures, for you to open or to ignore.";

struct Options {
    soak: Option<u64>,
    net: bool,
    disk: bool,
    dir: PathBuf,
    json: bool,
}

fn options(args: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut o = Options { soak: None, net: true, disk: true, dir: PathBuf::from("."), json: false };
    let mut args = args.into_iter().peekable();
    while let Some(a) = args.next() {
        match a.as_str() {
            "soak" => {
                let minutes = args.next_if(|m| !m.starts_with('-')).unwrap_or_else(|| "60".into());
                let minutes = minutes.parse().ok().filter(|m| (1..=10_080).contains(m));
                o.soak = Some(minutes.ok_or("soak takes a number of minutes from 1 to 10080 (a week)")?);
            }
            "--no-net" => o.net = false,
            "--no-disk" => o.disk = false,
            "--dir" => o.dir = args.next().ok_or("--dir needs a folder")?.into(),
            "--json" => o.json = true,
            "--help" | "-h" => return Err(HELP.into()),
            "--version" | "-V" => return Err(format!("vpsmeter {}", env!("CARGO_PKG_VERSION"))),
            _ => return Err(format!("vpsmeter does not know \"{a}\". See vpsmeter --help.")),
        }
    }
    Ok(o)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let asked = args.iter().any(|a| ["--help", "-h", "--version", "-V"].contains(&a.as_str()));
    let o = match options(args) {
        Ok(o) => o,
        Err(text) if asked => {
            println!("{text}");
            return ExitCode::SUCCESS;
        }
        Err(text) => {
            eprintln!("{text}");
            return ExitCode::from(2);
        }
    };
    let report = measure(&o);
    if o.json {
        println!("{}", report.json());
    } else {
        println!("\n{}\n  Compare it with other servers and their prices:\n  {}", report.table(), report.link());
    }
    ExitCode::SUCCESS
}

/// What is being tested, on the error stream so that --json stays clean. In a terminal each line replaces the last.
fn say(text: &str) {
    let mut err = std::io::stderr();
    let _ = if err.is_terminal() { write!(err, "\r\x1b[K{text}") } else { writeln!(err, "{text}") };
    let _ = err.flush();
}

fn measure(o: &Options) -> report::Report {
    let day = report::day_of(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()));
    let system = sys::system();
    let threads = system.threads;
    let mut r = report::Report {
        day,
        system,
        single: None,
        multi: None,
        steal: None,
        copy: None,
        latency: None,
        disk: None,
        net: None,
        soak: None,
    };

    if let Some(minutes) = o.soak {
        let windows = soak::run(threads, Duration::from_secs(minutes * 60), Duration::from_secs(10), |i, w| {
            let steal = w.steal.map_or(String::new(), |s| format!(", {s:.1}% taken by the host"));
            say(&format!("{} of {minutes} min: {:.0} points{steal}", (i + 1) / 6, w.score));
        });
        let s = soak::sum_up(&windows);
        (r.multi, r.steal, r.soak) = (Some(s.median), s.steal, Some(s));
    } else {
        let before = sys::ticks();
        say("Processor, one core (10 s)");
        r.single = Some(cpu::score(1, Duration::from_secs(2)));
        say("Processor, all cores (10 s)");
        r.multi = Some(cpu::score(threads, Duration::from_secs(2)));
        r.steal = sys::steal_since(before);
        say("Memory (4 s)");
        r.copy = mem::copy_gb_s(Duration::from_secs(2), r.system.free_memory);
        r.latency = mem::latency_ns(Duration::from_secs(2), r.system.free_memory);
        if o.disk {
            say("Disk (up to 30 s)");
            r.disk = test_disk(&o.dir).map_err(|e| say(&format!("The disk test did not run: {e}\n"))).ok();
        }
        if o.net {
            say("Network (12 s)");
            let net = net::measure(Duration::from_secs(6));
            net.trouble.iter().for_each(|t| eprintln!("  {t}"));
            r.net = Some(net);
        }
    }
    say("");
    r
}

fn test_disk(dir: &std::path::Path) -> std::io::Result<disk::Disk> {
    const SIZE: u64 = 1 << 30;
    if sys::free_disk(dir).is_some_and(|free| free < 2 * SIZE) {
        return Err(std::io::Error::other("it needs 2 GB of free space"));
    }
    disk::TestFile::create(dir, SIZE, Duration::from_secs(8))?.measure(Duration::from_secs(5))
}

#[cfg(test)]
mod tests {
    use super::options;

    fn of(args: &str) -> Result<super::Options, String> {
        options(args.split_whitespace().map(String::from))
    }

    #[test]
    fn reads_options() {
        let o = of("--no-net --dir /data --json").unwrap();
        assert!(!o.net && o.disk && o.json && o.soak.is_none() && o.dir.to_str() == Some("/data"));
        assert_eq!(of("soak").unwrap().soak, Some(60));
        assert_eq!(of("soak 5 --json").unwrap().soak, Some(5));
        assert_eq!(of("soak --json").unwrap().soak, Some(60));
        for bad in ["soak 0", "soak x", "soak 99999", "--dir", "--fast"] {
            assert!(of(bad).is_err(), "{bad}");
        }
    }
}
