//! Archive support: read-only virtual tree and explicit write operations.
//!
//! Stage 5 features live here: ZIP, TAR, TAR.GZ, TAR.XZ, 7z and RAR
//! (read-only via verified external tools) browsing and safe extraction, with
//! creation of new archives and integrity checks.
//! Extraction always rejects path traversal (`../`), absolute paths and
//! unsafe symbolic links. Limits on decompressed data and item count are
//! configurable.

pub mod create;
pub mod error;
pub mod extract;
pub mod integrity;
mod temp;
pub mod walk;
pub mod zip;

pub use create::{
    AddOptions, AddReport, CreateFormat, CreationOptions, CreationReport, add_to_archive,
    create_archive, create_seven_z_archive, create_tar_archive, create_tar_gz_archive,
    create_zip_archive,
};
pub use error::ArchiveError;
pub use extract::{
    ExtractOutcome, ExtractionOptions, ExtractionReport, extract_archive, extract_selected_entries,
};
pub use integrity::{IntegrityOptions, IntegrityReport, test_archive_integrity};
pub use walk::{
    ArchiveEntry, ArchiveFormat, ArchiveLimits, WalkControl, archive_entries,
    archive_entries_with_password, archive_walk, archive_walk_with_password, detect_format,
    seven_z_available, unrar_available,
};
pub use zip::{
    extract_zip_archive, extract_zip_entry, zip_entry_count, zip_entry_info, zip_entry_name,
    zip_entry_size,
};
