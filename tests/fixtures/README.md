# Test fixtures

Shared, read-only inputs for integration tests. Tests must copy fixtures into a
temporary directory (`tempfile`) before mutating anything; fixtures themselves
are never written to, renamed or deleted.

| File | Purpose |
|---|---|
| `sample.txt` | Known small text file for copy/read/preview tests. |
| `archives/sample.{zip,tar,tar.gz,tar.xz,7z,rar}` | Valid archive in every stage 5 read format: `top.txt` ("hello\n"), `sub/b.txt` ("world!\n"), empty directory `empty`, internal symlink `link.txt -> top.txt`. |
| `archives/empty.{zip,tar,tar.gz,tar.xz,7z,rar}` | Valid archive with no entries. |
| `archives/traversal.{zip,tar,tar.gz,tar.xz,7z,rar}` | Unsafe archive containing a single `../../escape` entry. |
| `archives/absolute.{zip,tar,tar.gz,tar.xz,rar}` | Unsafe archive containing a single absolute `/etc/passwd` entry (7z absolute paths are covered by parser unit tests). |
| `archives/symlink-escape.{zip,tar,tar.gz,tar.xz,7z,rar}` | Unsafe archive containing symlink `link -> ../../escape`. |
| `archives/generate.py` | Deterministic generator for the archive fixtures above (Python 3 + `7z`). |

Stage 6 remote integration tests use no committed network fixtures:

- FTP/FTPS offline tests use the built-in loopback server in
  `crates/fs-remote/src/ftp/test_server.rs`; SFTP offline tests use in-memory
  `known_hosts` data and the SMB offline tests use an in-memory fake backend.
- Live FTP/FTPS, SFTP (key and ssh-agent), SMB and keyring roundtrip tests are
  gated by `#[ignore]` and environment variables documented in
  `docs/security.md`; they run only against isolated local servers or
  throwaway containers. No real servers, credentials, keys or user data are
  committed here.

Rules:

- never commit real user data, credentials or large binaries;
- keep files small and deterministic so tests stay fast and offline;
- every fixture used by a test is documented in this table.
