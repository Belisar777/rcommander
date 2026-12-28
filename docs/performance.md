# Performance baseline

## Measurement environment

Measurements below were collected on 2026-12-28 in this workspace's Linux
environment: x86_64, Linux 7.0.0-48-generic, Intel Core Ultra 7 155H, with
31.8 GiB reported system memory. They are a local baseline, not a cross-machine
performance guarantee.

## 10,000-entry responsiveness benchmark

Run the reproducible local benchmark with:

```bash
cargo bench -p rcommander-tui --bench responsiveness
```

It creates 10,000 small files in a temporary directory, lists them through the
local backend, installs their view entries in a panel, copies the directory on
a worker, and calculates its size on the directory-size worker. A Ratatui
`TestBackend` render loop continues moving the panel cursor while the workers
run. The benchmark asserts both the listed and copied entry counts and the
directory-size result. The run reported:

| Measurement | Result |
| --- | ---: |
| Directory listing of 10,000 entries | 25.885 ms |
| `App` construction | 0.024 ms |
| Copy of 10,000 small files | 351.902 ms |
| Directory-size calculation | 40.472 ms |
| Render loop while workers ran | 351.684 ms |
| Render passes during worker activity | 234 |
| Peak resident memory for benchmark process | 10,148 KiB |

These are single-run elapsed times on the machine above and will vary with
filesystem cache, storage, and system load. The render pass count demonstrates
that the test UI continued to make progress while copy and size work ran.
Directory listing is measured through the local backend and applied to the
panel view model; filesystem I/O is outside the render loop.

## Process startup sample

The release binary was timed after a successful release build using
`/usr/bin/time -v target/release/rcommander --version`. The command completed
below the timer's 0.01-second display precision, with 4,876 KiB maximum
resident memory and no major page faults. This measures the short CLI version
path, not interactive TUI startup, so it must not be read as an interactive
startup measurement.
