# vpsmeter

How fast is this server, and does it stay that fast?

`vpsmeter` is one small program for Linux servers. It tests the processor, memory, disk and network in about a
minute. Its long mode keeps the server busy for as long as you like and tells you if it slows down, which a
short benchmark can't see.

- **Nothing is sent.** No account, no telemetry, no upload. The link it prints holds your figures, and only you
  decide whether to open it.
- **No dependencies.** It uses Rust's standard library and nothing else, so you can read all of what runs.
- **The same program everywhere.** A release is one static file, so your system's libraries don't change the score.

## Get it

```sh
curl -fsSL https://github.com/undefined83-org/vpsmeter/releases/latest/download/install.sh | sh
./vpsmeter
```

This saves one file, `vpsmeter`, in the current folder after checking its SHA-256. It needs no root and installs
nothing; delete the file when you are done. You can also take the file for your processor from the
[releases](https://github.com/undefined83-org/vpsmeter/releases). GitHub builds them from this repository, and you can
check that:

```sh
gh attestation verify vpsmeter --repo undefined83-org/vpsmeter
```

## Use

```sh
./vpsmeter                 # everything, in about a minute
./vpsmeter soak            # all cores busy for an hour
./vpsmeter soak 1440       # the same for a day
./vpsmeter --json          # for scripts
```

| Option | What it does |
|---|---|
| `--no-net` | Leaves out the network test, which moves up to 1 GB each way |
| `--no-disk` | Leaves out the disk test, which writes a 1 GB file and removes it |
| `--dir DIR` | Tests the disk that holds `DIR` instead of the current folder |

A soak uses all of the processor you pay for. Some providers limit servers that do so for hours: that is what it
finds out, but check your provider's fair-use terms first.

## What it measures

| Line | How |
|---|---|
| One core, all cores | Five jobs of 2 seconds each: hashing, sorting, matrices, compression and a search with many branches. The score is the geometric mean of their speeds. 1000 points is about one dedicated core of a Hetzner CCX13 |
| Taken by the host | The share of processor time the host gave to other servers during the test ("steal") |
| Memory copy, delay | Copying 128 MB blocks with one core, and reading from random places in 64 MB |
| Disk, 4 KB random | Reads and writes a second, half of each, 64 at a time, past the system's cache |
| Disk, 1 MB random | The same in large blocks, 8 at a time |
| Disk, safe write | How long a database waits until one 4 KB write is really on disk |
| Download, upload | Four connections to Cloudflare's nearest speed-test server for 6 seconds each way |

Scores of the same score version can be compared with each other. They can't be compared with Geekbench or
YABS: the tests are different.

## Compare your server

Open the link at the end of a run to see your result on
[Rate my VPS](https://cloud-pricing.undefined83.com/rate-my-vps), beside the prices of other servers.
[cloud-pricing](https://cloud-pricing.undefined83.com) compares the prices of over 120 providers every day.

## Build it yourself

```sh
cargo build --release
```

MIT licence.
