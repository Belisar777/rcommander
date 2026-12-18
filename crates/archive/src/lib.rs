//! Archive support: read-only virtual tree and explicit write operations.
//!
//! Stage 5 features live here: TAR format for browsing and safe extraction,
//! with creation of new TAR archives.
//! Extraction always rejects path traversal (`../`), absolute paths and
//! unsafe symbolic links. Limits on decompressed data and item count are
//! configurable.

pub mod error;
