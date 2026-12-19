//! Archive support: read-only virtual tree and explicit write operations.
//!
//! Stage 5 features live here: TAR and ZIP format for browsing and safe extraction,
//! with creation of new TAR archives.
//! Extraction always rejects path traversal (`../`), absolute paths and
//! unsafe symbolic links. Limits on decompressed data and item count are
//! configurable.

pub mod create;
pub mod error;
pub mod extract;
pub mod walk;
pub mod zip;

pub use create::{CreateFormat, CreationOptions, create_tar_archive};
pub use error::ArchiveError;
pub use extract::{ExtractionOptions, extract_archive};
pub use walk::{ArchiveEntry, ArchiveFormat};
pub use zip::{
    extract_zip_archive, extract_zip_entry, zip_entry_count, zip_entry_info, zip_entry_size,
};
