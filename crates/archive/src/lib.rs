//! Archive support: read-only virtual tree and explicit write operations.
//!
//! Stage 0 skeleton: no formats are implemented yet. ZIP, TAR, TAR.GZ, TAR.XZ,
//! 7z and RAR arrive in stage 5 with features 090–093, 095–096, 099–103, 105–107.
//! Extraction must reject path traversal, absolute paths and unsafe links.
