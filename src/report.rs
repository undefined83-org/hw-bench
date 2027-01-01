//! The results as a table, as JSON, and as a link to cloud-pricing.undefined83.com. The link only prints: it holds the
//! figures after its `#`, which a browser leaves out of its requests, and nothing is sent unless you open it.

use crate::cpu::SCORE_VERSION;
use crate::disk::Disk;
use crate::net::Net;
use crate::soak::Soak;
use crate::sys::System;

const PAGE: &str = "https://cloud-pricing.undefined83.com/rate-my-vps";

pub struct Report {
    pub day: String,
    pub system: System,
    pub single: Option<f64>,
    pub multi: Option<f64>,
    pub steal: Option<f64>,
    pub copy: Option<f64>,
    pub latency: Option<f64>,
    pub disk: Option<Disk>,
    pub net: Option<Net>,
    pub soak: Option<Soak>,
}

enum Value {
    Text(String),
    Number(f64, usize),
    Bool(bool),
}

impl Report {
    /// Every figure we have, under the name it carries in the JSON and in the link. Unknown figures are left out.
    fn values(&self) -> Vec<(&'static str, Value)> {
        let mut v = vec![
            ("tool", Value::Text("vpsmeter".into())),
            ("version", Value::Text(env!("CARGO_PKG_VERSION").into())),
            ("score_version", Value::Number(f64::from(SCORE_VERSION), 0)),
            ("day", Value::Text(self.day.clone())),
            ("vcpu", Value::Number(self.system.threads as f64, 0)),
        ];
        let mut number = |name, x: Option<f64>, digits| v.extend(x.map(|x| (name, Value::Number(x, digits))));
        number("ram_gb", self.system.memory.map(gib), 1);
        number("single", self.single, 0);
        number("multi", self.multi, 0);
        number("steal_pct", self.steal, 1);
        number("copy_gb_s", self.copy, 1);
        number("latency_ns", self.latency, 0);
        number("iops4k", self.disk.as_ref().map(|d| d.iops4k), 0);
        number("mbps1m", self.disk.as_ref().map(|d| d.mbps1m), 0);
        number("sync_ms", self.disk.as_ref().map(|d| d.sync_ms), 2);
        number("sync_ms_p99", self.disk.as_ref().map(|d| d.sync_ms_p99), 2);
        number("down", self.net.as_ref().and_then(|n| n.down), 0);
        number("up", self.net.as_ref().and_then(|n| n.up), 0);
        if let Some(s) = &self.soak {
            number("soak_windows", Some(s.windows as f64), 0);
            number("soak_first", Some(s.first), 0);
            number("soak_last", Some(s.last), 0);
            number("soak_median", Some(s.median), 0);
            number("soak_low", Some(s.low), 0);
        }
        let place = self.net.as_ref().and_then(|n| n.place.clone());
        for (name, text) in [("cpu", &self.system.cpu), ("vendor", &self.system.vendor), ("net_place", &place)] {
            v.extend(text.clone().map(|t| (name, Value::Text(t))));
        }
        v.extend(self.disk.as_ref().map(|d| ("disk_direct", Value::Bool(d.direct))));
        v
    }

    pub fn json(&self) -> String {
        let fields: Vec<String> = self
            .values()
            .into_iter()
            .map(|(name, v)| {
                format!(
                    "  \"{name}\": {}",
                    match v {
                        Value::Text(t) => quoted(&t),
                        Value::Number(n, digits) => format!("{n:.digits$}"),
                        Value::Bool(b) => b.to_string(),
                    }
                )
            })
            .collect();
        format!("{{\n{}\n}}", fields.join(",\n"))
    }

    pub fn link(&self) -> String {
        let fields: Vec<String> = self
            .values()
            .into_iter()
            .map(|(name, v)| {
                format!(
                    "{name}={}",
                    match v {
                        Value::Text(t) => escaped(&t),
                        Value::Number(n, digits) => format!("{n:.digits$}"),
                        Value::Bool(b) => b.to_string(),
                    }
                )
            })
            .collect();
        format!("{PAGE}#{}", fields.join("&"))
    }

    pub fn table(&self) -> String {
        let mut out = String::new();
        let mut row =
            |name: &str, value: Option<String>| out.push_str(&format!("  {name:<22}{}\n", value.unwrap_or_else(|| "not measured".into())));
        row("Processor", self.system.cpu.clone().or(Some("unknown".into())));
        row("Cores", Some(self.system.threads.to_string()));
        row("Memory", self.system.memory.map(|b| format!("{:.1} GiB", gib(b))).or(Some("unknown".into())));
        row("One core", self.single.map(|x| format!("{} points", thousands(x))));
        row("All cores", self.multi.map(|x| format!("{} points", thousands(x))));
        if let Some(s) = self.steal {
            row("Taken by the host", Some(format!("{s:.1}% of processor time")));
        }
        if let Some(s) = &self.soak {
            row("At the start", Some(format!("{} points", thousands(s.first))));
            row("At the end", Some(format!("{} points", thousands(s.last))));
            row("Slow moments", Some(format!("{} points", thousands(s.low))));
        } else {
            row("Memory copy", self.copy.map(|x| format!("{x:.1} GB/s")));
            row("Memory delay", self.latency.map(|x| format!("{x:.0} ns")));
            row("Disk, 4 KB random", self.disk.as_ref().map(|d| format!("{} a second", thousands(d.iops4k))));
            row("Disk, 1 MB random", self.disk.as_ref().map(|d| format!("{} MB/s", thousands(d.mbps1m))));
            row("Disk, safe write", self.disk.as_ref().map(|d| format!("{:.2} ms, 1 in 100 over {:.2} ms", d.sync_ms, d.sync_ms_p99)));
            row("Download", self.net.as_ref().and_then(|n| n.down).map(|x| format!("{} Mbit/s", thousands(x))));
            row("Upload", self.net.as_ref().and_then(|n| n.up).map(|x| format!("{} Mbit/s", thousands(x))));
        }
        if self.disk.as_ref().is_some_and(|d| !d.direct) {
            out.push_str("\n  This disk does not allow reads past the system's cache, so its figures may be too high.\n");
        }
        if let Some(s) = &self.soak {
            out.push_str(&format!("\n  {}\n", s.verdict()));
        }
        out
    }
}

fn gib(bytes: u64) -> f64 {
    bytes as f64 / f64::from(1 << 30)
}

fn thousands(x: f64) -> String {
    let digits = format!("{x:.0}");
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn quoted(s: &str) -> String {
    let mut out = String::from('"');
    for c in s.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn escaped(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' => (b as char).to_string(),
            b => format!("%{b:02X}"),
        })
        .collect()
}

/// Today in UTC, as 2027-01-31, from the seconds since 1970.
pub fn day_of(seconds: u64) -> String {
    // Howard Hinnant's days-to-date sum: https://howardhinnant.github.io/date_algorithms.html#civil_from_days
    let z = seconds / 86_400 + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + u64::from(m <= 2))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> Report {
        Report {
            day: day_of(1_798_761_600),
            system: System {
                cpu: Some("AMD \"EPYC\" & co".into()),
                threads: 2,
                memory: Some(4 << 30),
                free_memory: None,
                vendor: Some("Hetzner".into()),
            },
            single: Some(1234.4),
            multi: Some(2400.6),
            steal: Some(0.25),
            copy: None,
            latency: None,
            soak: None,
            disk: Some(Disk { iops4k: 51234.0, mbps1m: 1999.5, sync_ms: 0.123, sync_ms_p99: 1.0, direct: true }),
            net: Some(Net { down: Some(940.0), up: None, place: Some("FRA".into()), trouble: Vec::new() }),
        }
    }

    #[test]
    fn days() {
        assert_eq!(day_of(0), "1970-01-01");
        assert_eq!(day_of(951_782_400), "2000-02-29");
        assert_eq!(day_of(1_798_761_599), "2026-12-31");
        assert_eq!(day_of(1_798_761_600), "2027-01-01");
    }

    #[test]
    fn the_link_holds_every_figure_and_no_gap() {
        let link = report().link();
        assert!(link.starts_with("https://cloud-pricing.undefined83.com/rate-my-vps#tool=vpsmeter&version="), "{link}");
        assert!(link.contains("&single=1234&multi=2401&steal_pct=0.2&iops4k=51234&"), "{link}");
        assert!(link.contains("&cpu=AMD%20%22EPYC%22%20%26%20co&vendor=Hetzner&net_place=FRA"), "{link}");
        assert!(!link.contains("up=") && !link.contains("copy"), "{link}");
    }

    #[test]
    fn json_is_quoted() {
        let json = report().json();
        assert!(json.contains("\"cpu\": \"AMD \\\"EPYC\\\" & co\"") && json.contains("\"ram_gb\": 4.0"), "{json}");
    }

    #[test]
    fn the_table_says_what_is_missing() {
        let table = report().table();
        assert!(table.contains("Upload                not measured") && table.contains("51,234 a second"), "{table}");
    }
}
