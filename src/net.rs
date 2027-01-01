//! Network: download from and upload to Cloudflare's nearest speed-test server, over plain HTTP so the processor's
//! encryption speed is not part of it. At most 1 GB moves each way.

use std::io::{BufRead, BufReader, Error, ErrorKind, Read, Result, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

const HOST: &str = "speed.cloudflare.com";
const STREAMS: u64 = 4;
const MOST: u64 = 1_000_000_000;
const PIECE: u64 = 25_000_000;
/// What one download asks for. The service at times answers 429 to a large one and still serves a smaller one.
const PIECES: [u64; 4] = [PIECE, 10_000_000, 5_000_000, 1_000_000];
/// Downloads asked for ahead on each connection, so that none waits for the next answer and small pieces are as fast as large ones.
const AHEAD: usize = 3;
/// The first part of the time, in which a connection still speeds up, is left out.
const WARM: f64 = 0.25;

pub struct Net {
    pub down: Option<f64>,
    pub up: Option<f64>,
    /// The airport code of the city the test ran to, such as FRA.
    pub place: Option<String>,
    /// Why a direction has no figure.
    pub trouble: Vec<String>,
}

pub fn measure(time: Duration) -> Net {
    let place = Mutex::new(None);
    let mut trouble = Vec::new();
    let mut down = None;
    for piece in PIECES {
        match run(time, |count, end| download(count, end, &place, piece)) {
            Ok(speed) => {
                down = Some(speed);
                break;
            }
            Err(e) => trouble.push(format!("Download in pieces of {} KB: {e}", piece / 1000)),
        }
    }
    let up = run(time, upload).map_err(|e| trouble.push(format!("Upload: {e}"))).ok();
    Net { down, up, place: place.into_inner().unwrap_or(None), trouble }
}

/// Mbit a second over all streams together.
fn run(time: Duration, stream: impl Fn(&AtomicU64, Instant) -> Result<()> + Sync) -> Result<f64> {
    let moved = AtomicU64::new(0);
    let start = Instant::now();
    let end = start + time;
    thread::scope(|s| {
        let streams: Vec<_> = (0..STREAMS).map(|_| s.spawn(|| stream(&moved, end))).collect();
        let (mut from, mut last) = ((0, start), (0, start));
        while streams.iter().any(|t| !t.is_finished()) && Instant::now() < end {
            thread::sleep(Duration::from_millis(50));
            last = (moved.load(Relaxed), Instant::now());
            if start.elapsed() < time.mul_f64(WARM) {
                from = last;
            }
        }
        let failed = streams.into_iter().filter_map(|t| t.join().ok()?.err()).last();
        let (bytes, seconds) = (last.0 - from.0, (last.1 - from.1).as_secs_f64());
        match (failed, bytes) {
            (Some(e), 0) => Err(e),
            // A connection was refused: the others alone would read too low.
            (Some(e), _) if e.kind() == ErrorKind::Other => Err(e),
            (_, 0) => Err(Error::from(ErrorKind::UnexpectedEof)),
            _ => Ok(bytes as f64 * 8.0 / 1e6 / seconds),
        }
    })
}

fn connect() -> Result<TcpStream> {
    let mut last = Error::from(ErrorKind::NotFound);
    for address in (HOST, 80).to_socket_addrs()? {
        match TcpStream::connect_timeout(&address, Duration::from_secs(4)) {
            Ok(s) => {
                s.set_read_timeout(Some(Duration::from_secs(4)))?;
                s.set_write_timeout(Some(Duration::from_secs(4)))?;
                return Ok(s);
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn download(moved: &AtomicU64, end: Instant, place: &Mutex<Option<String>>, piece: u64) -> Result<()> {
    let mut reader = BufReader::with_capacity(256 * 1024, connect()?);
    let mut part = vec![0u8; 256 * 1024];
    let ask = format!("GET /__down?bytes={piece} HTTP/1.1\r\nHost: {HOST}\r\nUser-Agent: vpsmeter/{}\r\n\r\n", env!("CARGO_PKG_VERSION"));
    reader.get_mut().write_all(ask.repeat(AHEAD - 1).as_bytes())?;
    while Instant::now() < end && moved.load(Relaxed) < MOST {
        reader.get_mut().write_all(ask.as_bytes())?;
        let head = answer(&mut reader)?;
        if let (Some(p), Ok(mut at)) = (head.place, place.lock()) {
            at.get_or_insert(p);
        }
        let mut left = head.length.ok_or(ErrorKind::InvalidData)?;
        while left > 0 {
            if Instant::now() >= end {
                return Ok(());
            }
            let want = part.len().min(left as usize);
            let n = reader.read(&mut part[..want])? as u64;
            if n == 0 {
                return Err(ErrorKind::UnexpectedEof.into());
            }
            left -= n;
            moved.fetch_add(n, Relaxed);
        }
    }
    Ok(())
}

fn upload(moved: &AtomicU64, end: Instant) -> Result<()> {
    let mut reader = BufReader::new(connect()?);
    let part = vec![0x5au8; 64 * 1024];
    while Instant::now() < end && moved.load(Relaxed) < MOST {
        let type_ = "application/octet-stream";
        write!(
            reader.get_mut(),
            "POST /__up HTTP/1.1\r\nHost: {HOST}\r\nUser-Agent: vpsmeter/{}\r\nContent-Type: {type_}\r\nContent-Length: {PIECE}\r\n\r\n",
            env!("CARGO_PKG_VERSION")
        )?;
        let mut left = PIECE;
        while left > 0 {
            if Instant::now() >= end {
                return Ok(());
            }
            let n = part.len().min(left as usize);
            reader.get_mut().write_all(&part[..n])?;
            left -= n as u64;
            moved.fetch_add(n as u64, Relaxed);
        }
        let head = answer(&mut reader)?;
        std::io::copy(&mut (&mut reader).take(head.length.unwrap_or(0)), &mut std::io::sink())?;
    }
    Ok(())
}

struct Head {
    length: Option<u64>,
    place: Option<String>,
}
/// Reads an answer up to its body. Anything but 200 is an error.
fn answer(reader: &mut impl BufRead) -> Result<Head> {
    let mut head = Head { length: None, place: None };
    let mut line = String::new();
    let mut status = String::new();
    for i in 0..100 {
        line.clear();
        reader.by_ref().take(8192).read_line(&mut line)?;
        let text = line.trim_end();
        if i == 0 {
            status = text.split(' ').nth(1).unwrap_or_default().into();
        } else if text.is_empty() {
            return if status == "200" { Ok(head) } else { Err(Error::other(format!("{HOST} answered {status}"))) };
        } else if let Some((name, value)) = text.split_once(':') {
            let value = value.trim();
            if name.eq_ignore_ascii_case("content-length") {
                head.length = value.parse().ok();
            } else if name.eq_ignore_ascii_case("cf-ray") {
                head.place =
                    value.rsplit('-').next().filter(|p| p.len() == 3 && p.bytes().all(|b| b.is_ascii_uppercase())).map(str::to_string);
            }
        }
    }
    Err(ErrorKind::InvalidData.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_answer() {
        let mut ok = &b"HTTP/1.1 200 OK\r\nContent-Length: 25\r\nCF-RAY: 9b71-FRA\r\n\r\nbody"[..];
        let head = answer(&mut ok).unwrap();
        assert_eq!((head.length, head.place.as_deref(), ok), (Some(25), Some("FRA"), &b"body"[..]));
        let refused = answer(&mut &b"HTTP/1.1 429 Too Many Requests\r\n\r\n"[..]).err().unwrap();
        assert_eq!(refused.to_string(), "speed.cloudflare.com answered 429");
        assert!(answer(&mut &b"nonsense"[..]).is_err());
    }

    #[test]
    fn counts_what_moved() {
        let mbits = run(Duration::from_millis(400), |moved, end| {
            while Instant::now() < end {
                thread::sleep(Duration::from_millis(1));
                moved.fetch_add(1000, Relaxed);
            }
            Ok(())
        })
        .unwrap();
        assert!(mbits > 1.0 && mbits < 33.0, "{mbits}");
        assert!(run(Duration::from_millis(100), |_, _| Err(ErrorKind::NotFound.into())).is_err());
        let first = AtomicU64::new(0);
        let one_refused = run(Duration::from_millis(300), |moved, end| {
            if first.fetch_add(1, Relaxed) == 0 {
                return Err(Error::other("answered 429"));
            }
            while Instant::now() < end {
                thread::sleep(Duration::from_millis(1));
                moved.fetch_add(1000, Relaxed);
            }
            Ok(())
        });
        assert!(one_refused.is_err());
    }
}
