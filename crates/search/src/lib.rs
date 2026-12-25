//! Search, filtering and metadata queries for rcommander.
//!
//! Stage 4 features live here: quick and recursive search (073–081), saved
//! filters and virtual panel support types (086, 087), optional ripgrep and
//! fd integration (088, 089), duplicate detection (082, 192), empty
//! directories (083), largest files (084), disk usage and free space
//! (180, 181), directory sizes and space analysis (193, 194), directory and
//! file comparison (046, 140) and text previews with encoding detection
//! (015, 141, 142, 145).
//!
//! The crate is independent of the terminal and never invokes a shell.

mod analysis;
mod compare;
mod duplicates;
pub mod error;
mod preview;
mod query;
mod space;
mod tools;
mod walk;
mod worker;

pub use analysis::{
    EmptyDirectoriesReport, LargestFilesReport, find_empty_directories, find_largest_files,
    largest_files,
};
pub use compare::{
    ComparisonKind, DirectoryComparison, DirectoryDifference, FileComparison, SyncAction,
    SyncChangeKind, SyncConflict, SyncDirection, SyncPlan, bidirectional_sync_available,
    compare_directories, compare_files, plan_sync_directories,
};
pub use duplicates::{DuplicateGroup, DuplicateReport, find_duplicates};
pub use error::{Result, SearchError};
pub use preview::{
    DEFAULT_PREVIEW_BYTES, DEFAULT_PREVIEW_LINES, DecodedText, Preview, PreviewKind,
    PreviewOptions, TextEncoding, decode_text, detect_encoding, preview_path,
};
pub use query::{
    ContentMatch, DEFAULT_MAX_RESULTS, RegexTarget, SearchOptions, SearchQuery, SearchReport,
    SearchResult, SizeFilter, TimeFilter, search, stat_entry,
};
pub use space::{
    DirectoryUsage, DiskSpace, ExtensionUsage, SpaceAnalysis, analyze_space, directory_size,
    directory_usage, disk_space, format_bytes,
};
pub use tools::{ExternalTools, FD_DEFAULT_PROGRAM, RIPGREP_DEFAULT_PROGRAM, search_with_tools};
pub use worker::{
    DirectorySizeUpdate, describe_update, measure_directories, spawn_directory_sizes,
};
