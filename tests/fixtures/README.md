# Test fixtures

Shared, read-only inputs for integration tests. Tests must copy fixtures into a
temporary directory (`tempfile`) before mutating anything; fixtures themselves
are never written to, renamed or deleted.

| File | Purpose |
|---|---|
| `sample.txt` | Known small text file for copy/read/preview tests. |

Planned fixtures for later stages (do not add before the owning stage):

- stage 3: names with diacritics and spaces for the rename preview tests;
- stage 5: ZIP, TAR, TAR.GZ, TAR.XZ, 7z and RAR archives, including one with a
  `../../escape` entry for the path traversal test;
- stage 6: local FTP/SFTP/SMB test server configuration, never real servers.

Rules:

- never commit real user data, credentials or large binaries;
- keep files small and deterministic so tests stay fast and offline;
- every fixture used by a test is documented in this table.
