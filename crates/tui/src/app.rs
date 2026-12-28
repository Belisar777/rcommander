//! Application state for the two-panel shell (features 001, 002, 003, 004,
//! 006, 007, 008, 009, 012, 013, 016, 020, 023, 024, 025, 026, 027, 030, 032,
//! 164).
//!
//! State is kept independent of the terminal so navigation, marking, sorting,
//! quick filtering, history, favorites, file information, the command palette,
//! the context menu, the configuration dialog, panel switching and mouse
//! handling can be tested without a real terminal. Directory contents are
//! requested from `FileBackend` by the event loop and applied here only when
//! the result still belongs to the panel's current directory.

use std::collections::{BTreeMap, VecDeque};
use std::ffi::{OsStr, OsString};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use ratatui::layout::Rect;
use rcommander_archive::{ArchiveLimits, CreateFormat, archive_entries, detect_format};
use rcommander_config::{
    Action, Column, Config, ConnectionKind, ConnectionProfile, KeyProfile, Keymap, SavedFilter,
    SortKey,
};
use rcommander_core::journal::BatchRenameChange;
use rcommander_core::queue::{OperationId, OperationState, QueueEvent};
use rcommander_core::{CoreError, OperationKind, OperationLogEntry, OperationStatus, Result};
use rcommander_fs_remote::{TransferProgress, TransferReport};
use rcommander_rename::{
    Candidate, ExecutionFailure, ExecutionOutcome, ItemState, RecoveryIssue, RenamePlan,
};
use rcommander_search::{Preview, PreviewKind, PreviewOptions, SyncDirection, SyncPlan};

use crate::archive_panel::ArchivePanel;
use crate::archive_worker::{ArchiveOutcome, ArchiveRequest};
use crate::batch_rename_dialog::BatchRenameDialog;
use crate::clipboard::copy_to_clipboard;
use crate::command_line::{
    CommandHistory, CommandLine, CompletionOutcome, ParsedCommand, parse_command,
};
use crate::config_dialog::{ChangeDirection, ConfigDialog};
use crate::confirm_dialog::ConfirmDialog;
use crate::copy_dialog::CopyDialog;
use crate::create_dialog::{CreateDialog, CreateKind};
use crate::delete_dialog::{DeleteDialog, DeleteTarget};
use crate::geometry;
use crate::git_status_worker::{GitStatusOutcome, GitStatusState};
use crate::info::FileInfo;
use crate::input::{
    BatchRenameInput, CommandLineInput, ConfigDialogInput, FilterInput, LinkInput, PaletteInput,
    PermissionInput, PointerEvent, PointerKind, SearchInput, VirtualPanelInput,
};
use crate::link_dialog::{LinkDialog, LinkKind};
use crate::palette::{
    Command, CommandPalette, ContextMenu, all_command_items, entry_context_items,
    panel_context_items,
};
use crate::panel::{Motion, Panel, PanelEntry, PanelId};
use crate::permission_dialog::{PermissionDialog, PermissionKind, mode_label};
use crate::rename_dialog::RenameDialog;
use crate::search_dialog::{SearchDialog, SearchDialogAction, external_tools};
use crate::search_worker::{SearchOutcome, SearchRequest};
use crate::selection::{SelectionDialog, SelectionMode};
use crate::sync_dialog::{SyncDialog, SyncDialogAction};
use crate::sync_worker::{SyncApplyRequest, SyncExecutionOutcome, SyncRequest};
use crate::theme::EntryKind;
use crate::transfer_worker::{TransferOutcome, TransferTask, TransferUpdate};
use crate::virtual_panel::VirtualPanel;

/// Warning shown while read-only mode is active (feature 198).
///
/// The application can refuse its own writes and the writes requested from its
/// shell actions, but commands started outside the application cannot be
/// restricted by it.
pub const READ_ONLY_WARNING: &str = "READ-ONLY · external shells unrestricted";

/// Visible state of the latest background transfer (features 128, 129).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferDisplay {
    label: String,
    progress: TransferProgress,
    outcome: Option<TransferOutcome>,
    queue_id: Option<OperationId>,
}

/// One non-terminal entry in the background operation queue (feature 184).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferQueueItem {
    id: OperationId,
    label: String,
    state: OperationState,
}

impl TransferQueueItem {
    /// Queue operation identifier.
    #[must_use]
    pub fn id(&self) -> OperationId {
        self.id
    }

    /// Human-readable operation label.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Current typed queue state.
    #[must_use]
    pub fn state(&self) -> &OperationState {
        &self.state
    }
}

impl TransferDisplay {
    /// User-facing transfer label.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Latest progress snapshot with total and transferred bytes.
    #[must_use]
    pub fn progress(&self) -> &TransferProgress {
        &self.progress
    }

    /// Final outcome once the worker finished; `None` while running.
    #[must_use]
    pub fn outcome(&self) -> Option<&TransferOutcome> {
        self.outcome.as_ref()
    }

    /// True while the transfer has not reported a final outcome.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.outcome.is_none()
    }

    /// Error message when the transfer failed.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        match &self.outcome {
            Some(TransferOutcome::Failed(message)) => Some(message),
            _ => None,
        }
    }

    /// Compact status-line summary including totals and error state.
    #[must_use]
    pub fn summary(&self) -> String {
        let progress = &self.progress;
        let label = if self.label.is_empty() {
            "transfer"
        } else {
            self.label.as_str()
        };
        let percent = if progress.total_bytes == 0 {
            0
        } else {
            progress
                .transferred_bytes
                .saturating_mul(100)
                .checked_div(progress.total_bytes)
                .unwrap_or(100)
                .min(100)
        };
        let running = format!(
            "Transfer {label}: {} {}/{} files, {} / {} ({}%)",
            progress.phase.label(),
            progress.completed_files,
            progress.total_files,
            crate::columns::size_label(progress.transferred_bytes),
            crate::columns::size_label(progress.total_bytes),
            percent
        );
        match &self.outcome {
            None => running,
            Some(TransferOutcome::Completed(_)) => format!("Transfer {label}: complete"),
            Some(TransferOutcome::Cancelled) => format!("Transfer {label}: cancelled"),
            Some(TransferOutcome::Failed(_)) => format!("Transfer {label}: failed"),
        }
    }
}

/// One configured favorite directory shown in the favorites overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FavoriteDirectory {
    /// Label displayed in the list.
    pub name: String,
    /// Absolute directory path.
    pub path: PathBuf,
}

/// A pending request to open a saved remote connection profile in one panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionRequest {
    /// Panel that will switch to the remote backend.
    pub panel: PanelId,
    /// Profile selected in the connections overlay.
    pub profile: ConnectionProfile,
}

/// Connection metadata shown for a panel using a remote backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelConnection {
    /// Profile name from `[connections] profiles`.
    pub profile_name: String,
    /// Safe display label without credentials.
    pub label: String,
}

/// Human-readable, credential-free profile summary for the dialog and panel.
#[must_use]
pub fn connection_label(profile: &ConnectionProfile) -> String {
    let kind = match profile.kind {
        ConnectionKind::Ftp => "ftp",
        ConnectionKind::Ftps => "ftps",
        ConnectionKind::Sftp => "sftp",
        ConnectionKind::Smb => "smb",
    };
    format!(
        "{}@{}:{} ({kind})",
        profile.username,
        profile.host,
        profile.effective_port()
    )
}

/// Plain-text or metadata preview shown in the other panel (feature 015).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickPreview {
    /// Panel whose current entry is previewed.
    pub source_panel: PanelId,
    /// Panel that displays the preview instead of its listing.
    pub target_panel: PanelId,
    /// Exact path that was previewed.
    pub path: PathBuf,
    /// Bounded preview content, or an error carrying the exact path.
    pub preview: std::result::Result<Preview, String>,
}

impl QuickPreview {
    /// Human-readable preview kind for the panel header.
    #[must_use]
    pub fn kind_label(&self) -> &'static str {
        match &self.preview {
            Ok(preview) => match preview.kind {
                PreviewKind::Text => "text",
                PreviewKind::Markdown => "Markdown source",
                PreviewKind::Json => "JSON source",
                PreviewKind::Directory => "directory",
                PreviewKind::Binary => "binary/metadata",
            },
            Err(_) => "error",
        }
    }
}

/// How an explicit open request is fulfilled by the event loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenKind {
    /// Default system application through GIO (feature 202).
    System,
    /// Configured external editor (feature 132).
    Editor,
    /// Explicitly confirmed execution of an executable file.
    Run,
    /// Configured custom action from the palette, context menu or association
    /// (features 159–161).
    Custom,
}

/// An exact path the event loop hands to an external program.
///
/// The application state records only the kind and exact `PathBuf`; process
/// launching happens outside the pure state in `crates/app/src/launch.rs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenRequest {
    /// Which external program should handle the path.
    pub kind: OpenKind,
    /// Exact path of the selected entry or active panel directory.
    pub path: PathBuf,
    /// Configured custom action id when `kind` is [`OpenKind::Custom`].
    pub custom_action: Option<String>,
}

/// How an integrated command-line request is executed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandRequestKind {
    /// Program plus literal arguments without a shell (features 165, 166).
    Program {
        /// Program name or path.
        program: OsString,
        /// Literal arguments.
        arguments: Vec<OsString>,
    },
    /// Explicit `!` shell script passed as one `sh -c` argument (feature 165).
    Shell {
        /// Raw shell script.
        script: OsString,
    },
}

/// A validated command waiting for the event loop to launch it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandRequest {
    /// Program request or explicit shell request.
    pub kind: CommandRequestKind,
    /// Active local panel directory used as the child working directory.
    pub working_directory: Option<PathBuf>,
}

/// Interactive program requested by a shell or terminal action
/// (features 169–173).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShellKind {
    /// User shell from `[external].shell`, `$SHELL` or `/bin/sh` (feature 169).
    Default,
    /// Configured Bash command (feature 170).
    Bash,
    /// Configured Zsh command (feature 171).
    Zsh,
    /// Configured terminal emulator in the active directory (feature 173).
    Terminal,
}

impl ShellKind {
    /// Stable lowercase label used in logs and documentation.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Default => "shell",
            Self::Bash => "bash",
            Self::Zsh => "zsh",
            Self::Terminal => "terminal",
        }
    }

    const fn title(self) -> &'static str {
        match self {
            Self::Default => "Shell",
            Self::Bash => "Bash",
            Self::Zsh => "Zsh",
            Self::Terminal => "Terminal",
        }
    }

    const fn action_description(self) -> &'static str {
        match self {
            Self::Default => "opening a shell",
            Self::Bash => "opening Bash",
            Self::Zsh => "opening Zsh",
            Self::Terminal => "opening a terminal",
        }
    }
}

/// A shell or terminal launch waiting for the event loop to release the
/// terminal and start the configured program (features 169–173).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellRequest {
    /// Which interactive program to start.
    pub kind: ShellKind,
    /// Exact active local panel directory as the child working directory.
    pub working_directory: PathBuf,
}

/// A pending explicit execution with its confirmation dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunConfirmation {
    /// Confirmation describing the exact executable path.
    pub dialog: ConfirmDialog,
    /// Executable that will run when the user confirms.
    pub path: PathBuf,
}

/// A permission operation waiting for explicit one-operation sudo approval.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivilegeConfirmation {
    /// Dialog naming the exact operation and target.
    pub dialog: ConfirmDialog,
    /// Permission request to run only after confirmation.
    pub request: PermissionRequest,
}

/// A validated request to create one directory or empty file.
///
/// The application records the exact parent directory and name; the event
/// loop performs the backend call, so the state never touches the filesystem
/// itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateRequest {
    /// Panel whose directory received the request.
    pub panel: PanelId,
    /// What to create.
    pub kind: CreateKind,
    /// Parent directory shown by the panel.
    pub directory: PathBuf,
    /// Exact raw name.
    pub name: OsString,
}

impl CreateRequest {
    /// Target path inside the parent directory.
    #[must_use]
    pub fn target(&self) -> PathBuf {
        self.directory.join(&self.name)
    }
}

/// A validated request to rename one entry within its directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameRequest {
    /// Panel the source entry belongs to.
    pub panel: PanelId,
    /// Exact source path.
    pub source: PathBuf,
    /// Exact new name.
    pub new_name: OsString,
    /// True only after the user explicitly confirmed replacing the target.
    pub replace: bool,
}

/// A validated request to copy one entry next to itself under a new name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyRequest {
    /// Panel the source entry belongs to.
    pub panel: PanelId,
    /// Exact source path.
    pub source: PathBuf,
    /// Exact target name next to the source.
    pub new_name: OsString,
    /// True only after the user explicitly confirmed replacing the target.
    pub replace: bool,
}

impl CopyRequest {
    /// Target path next to the source.
    #[must_use]
    pub fn target(&self) -> PathBuf {
        self.source.with_file_name(&self.new_name)
    }
}

/// A validated request to move one entry into the other panel's directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveRequest {
    /// Panel the source entry belongs to.
    pub source_panel: PanelId,
    /// Panel whose directory receives the entry.
    pub destination_panel: PanelId,
    /// Exact source path.
    pub source: PathBuf,
    /// Exact destination directory.
    pub destination: PathBuf,
    /// Exact name kept in the destination directory.
    pub name: OsString,
    /// True only after the user explicitly confirmed replacing the target.
    pub replace: bool,
}

impl MoveRequest {
    /// Target path inside the destination directory.
    #[must_use]
    pub fn target(&self) -> PathBuf {
        self.destination.join(&self.name)
    }
}

/// A validated request to create a symbolic or hard link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkRequest {
    /// Panel whose directory receives the new link.
    pub panel: PanelId,
    /// Link kind requested by the dialog.
    pub kind: LinkKind,
    /// For symbolic links the stored target; for hard links the exact source.
    pub target: PathBuf,
    /// Directory that will contain the new link entry.
    pub directory: PathBuf,
    /// Exact name of the new link entry.
    pub name: OsString,
    /// True only after explicit confirmation of a broken symbolic link.
    pub allow_dangling: bool,
}

impl LinkRequest {
    /// Path of the new link entry inside its directory.
    #[must_use]
    pub fn link_path(&self) -> PathBuf {
        self.directory.join(&self.name)
    }
}

/// A pending broken-link request with its explicit confirmation dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkConfirmation {
    /// Confirmation describing the exact target and link path.
    pub dialog: ConfirmDialog,
    /// Request that will run when the user confirms.
    pub request: LinkRequest,
}

/// Validated metadata change selected in a permission dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionChange {
    /// New permission bits (`0o0000..=0o7777`).
    Mode(u32),
    /// New numeric owning user and group.
    Owner {
        /// Numeric user id.
        uid: u32,
        /// Numeric group id.
        gid: u32,
    },
}

/// A validated request to change permissions or ownership of one entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionRequest {
    /// Panel containing the target entry.
    pub panel: PanelId,
    /// Exact target path.
    pub target: PathBuf,
    /// Validated change to apply.
    pub change: PermissionChange,
}

impl PermissionRequest {
    /// Dialog kind that produced this request.
    #[must_use]
    pub const fn kind(&self) -> PermissionKind {
        match self.change {
            PermissionChange::Mode(_) => PermissionKind::Mode,
            PermissionChange::Owner { .. } => PermissionKind::Owner,
        }
    }
}

/// A validated request to permanently delete one or more exact paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteRequest {
    /// Panel whose entries are being deleted.
    pub panel: PanelId,
    /// Exact targets in deletion order.
    pub targets: Vec<DeleteTarget>,
}

impl DeleteRequest {
    /// Number of items in the batch.
    #[must_use]
    pub fn count(&self) -> usize {
        self.targets.len()
    }
}

/// A validated batch rename plan waiting for the event loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchRenameRequest {
    /// Panel whose entries are being renamed.
    pub panel: PanelId,
    /// Directory containing the entries.
    pub directory: PathBuf,
    /// Validated two-phase plan.
    pub plan: RenamePlan,
}

/// A request to undo the last recorded batch rename.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchUndoRequest {
    /// Panel whose backend executed the batch.
    pub panel: PanelId,
    /// Directory where the batch was executed.
    pub directory: PathBuf,
    /// Original → target pairs recorded after the successful batch.
    pub changes: Vec<BatchRenameChange>,
}

/// Result handed back from the event loop for a pending undo.
pub type UndoOutcome = std::result::Result<ExecutionOutcome, String>;

impl RenameRequest {
    /// Target path next to the source.
    #[must_use]
    pub fn target(&self) -> PathBuf {
        self.source.with_file_name(&self.new_name)
    }
}

/// A pending rename together with the confirmation overlay shown to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameConfirmation {
    /// Dialog describing the exact replacement.
    pub dialog: ConfirmDialog,
    /// Request that will run when the user confirms.
    pub request: RenameRequest,
}

/// A pending copy together with the confirmation overlay shown to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyConfirmation {
    /// Dialog describing the exact replacement.
    pub dialog: ConfirmDialog,
    /// Request that will run when the user confirms.
    pub request: CopyRequest,
}

/// A pending move together with the confirmation overlay shown to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveConfirmation {
    /// Dialog describing the exact replacement.
    pub dialog: ConfirmDialog,
    /// Request that will run when the user confirms.
    pub request: MoveRequest,
}

/// Startup options derived from the configuration file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellOptions {
    /// Show entries whose name starts with a dot.
    pub show_hidden: bool,
    /// Initial sort key for both panels (feature 007).
    pub sort_by: SortKey,
    /// Columns shown in both panels (feature 008).
    pub columns: Vec<Column>,
    /// Favorite directories offered by the favorites overlay (feature 013).
    pub favorites: Vec<FavoriteDirectory>,
    /// Keymap used to list shortcuts in the command palette and context menu
    /// (features 003, 020).
    pub keymap: Keymap,
    /// Complete validated configuration edited by the configuration dialog
    /// (feature 164).
    pub config: Config,
    /// Refuse archive and file writes in read-only mode (feature 198).
    pub read_only: bool,
    /// Whether the process effective user is root (feature 182).
    pub running_as_root: bool,
    /// Path of the private last-session file, when persistence is enabled.
    pub session_path: Option<std::path::PathBuf>,
    /// Path of the TOML configuration file used by the live reload action.
    pub config_path: Option<std::path::PathBuf>,
}

impl Default for ShellOptions {
    fn default() -> Self {
        Self {
            show_hidden: false,
            sort_by: SortKey::Name,
            columns: vec![Column::Name],
            favorites: Vec::new(),
            keymap: Keymap::for_profile(KeyProfile::Default),
            config: Config::default(),
            read_only: false,
            running_as_root: false,
            session_path: None,
            config_path: None,
        }
    }
}

/// Interactive state independent of the terminal backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    panels: [Panel; 2],
    active_panel: PanelId,
    show_hidden: bool,
    columns: Vec<Column>,
    favorites: Vec<FavoriteDirectory>,
    favorites_open: bool,
    favorites_cursor: usize,
    connections_open: bool,
    connections_cursor: usize,
    pending_connection: Option<ConnectionRequest>,
    panel_connections: [Option<PanelConnection>; 2],
    info_open: bool,
    palette: Option<CommandPalette>,
    help_open: bool,
    help_scroll: usize,
    context_menu: Option<ContextMenu>,
    config_dialog: Option<ConfigDialog>,
    selection_dialog: Option<SelectionDialog>,
    create_dialog: Option<CreateDialog>,
    pending_create: Option<CreateRequest>,
    delete_dialog: Option<DeleteDialog>,
    pending_delete: Option<DeleteRequest>,
    rename_dialog: Option<RenameDialog>,
    batch_rename_dialog: Option<BatchRenameDialog>,
    copy_dialog: Option<CopyDialog>,
    link_dialog: Option<LinkDialog>,
    permission_dialog: Option<PermissionDialog>,
    search_dialog: Option<SearchDialog>,
    sync_dialog: Option<SyncDialog>,
    virtual_panel: Option<VirtualPanel>,
    archive_panel: Option<ArchivePanel>,
    pending_archive_request: Option<ArchiveRequest>,
    pending_search: Option<SearchRequest>,
    pending_sync_plan: Option<SyncRequest>,
    pending_sync_apply: Option<SyncApplyRequest>,
    sync_in_progress: bool,
    pending_transfers: VecDeque<TransferTask>,
    transfer: Option<TransferDisplay>,
    transfer_queue: BTreeMap<OperationId, TransferQueueItem>,
    active_transfer_id: Option<OperationId>,
    transfer_cancel_requested: bool,
    transfer_pause_requested: bool,
    transfer_resume_requested: bool,
    quick_preview: Option<QuickPreview>,
    directory_sizes: BTreeMap<PathBuf, u64>,
    pending_rename: Option<RenameRequest>,
    pending_batch_rename: Option<BatchRenameRequest>,
    pending_undo: Option<BatchUndoRequest>,
    pending_copy: Option<CopyRequest>,
    pending_move: Option<MoveRequest>,
    pending_copy_other: Option<MoveRequest>,
    pending_link: Option<LinkRequest>,
    pending_permission: Option<PermissionRequest>,
    pending_privileged_permission: Option<PermissionRequest>,
    rename_confirm: Option<RenameConfirmation>,
    copy_confirm: Option<CopyConfirmation>,
    move_confirm: Option<MoveConfirmation>,
    link_confirm: Option<LinkConfirmation>,
    run_confirm: Option<RunConfirmation>,
    privilege_confirm: Option<PrivilegeConfirmation>,
    pending_open: Option<OpenRequest>,
    journal: rcommander_core::journal::Journal,
    batch_rename_panel: Option<PanelId>,
    config: Config,
    keymap: Keymap,
    filter_editing: bool,
    command_line: Option<CommandLine>,
    command_line_with_selection: bool,
    git_status: Option<GitStatusOutcome>,
    command_history: CommandHistory,
    pending_command: Option<CommandRequest>,
    pending_shell: Option<ShellRequest>,
    quitting: bool,
    read_only: bool,
    running_as_root: bool,
    notice: Option<String>,
    config_reload_requested: bool,
}

impl App {
    /// Creates the shell with the left panel active, no entries and hidden
    /// files filtered out.
    #[must_use]
    pub fn new() -> Self {
        Self::with_options(ShellOptions::default())
    }

    /// Creates the shell with an explicit hidden-file setting.
    #[must_use]
    pub fn with_hidden_files(show_hidden: bool) -> Self {
        Self::with_options(ShellOptions {
            show_hidden,
            ..ShellOptions::default()
        })
    }

    /// Creates the shell from validated startup options.
    #[must_use]
    pub fn with_options(options: ShellOptions) -> Self {
        let mut columns = options.columns;
        if !columns.contains(&Column::Name) {
            columns.insert(0, Column::Name);
        }

        let mut panels = [Panel::new(), Panel::new()];
        for panel in &mut panels {
            panel.set_sort_key(options.sort_by, options.show_hidden);
        }

        Self {
            panels,
            active_panel: PanelId::Left,
            show_hidden: options.show_hidden,
            columns,
            favorites: options.favorites,
            favorites_open: false,
            favorites_cursor: 0,
            connections_open: false,
            connections_cursor: 0,
            pending_connection: None,
            panel_connections: [None, None],
            info_open: false,
            palette: None,
            help_open: false,
            help_scroll: 0,
            context_menu: None,
            config_dialog: None,
            selection_dialog: None,
            create_dialog: None,
            pending_create: None,
            delete_dialog: None,
            pending_delete: None,
            rename_dialog: None,
            batch_rename_dialog: None,
            copy_dialog: None,
            link_dialog: None,
            permission_dialog: None,
            search_dialog: None,
            sync_dialog: None,
            virtual_panel: None,
            archive_panel: None,
            pending_archive_request: None,
            pending_search: None,
            pending_sync_plan: None,
            pending_sync_apply: None,
            sync_in_progress: false,
            pending_transfers: VecDeque::new(),
            transfer: None,
            transfer_queue: BTreeMap::new(),
            active_transfer_id: None,
            transfer_cancel_requested: false,
            transfer_pause_requested: false,
            transfer_resume_requested: false,
            quick_preview: None,
            directory_sizes: BTreeMap::new(),
            pending_rename: None,
            pending_batch_rename: None,
            pending_undo: None,
            pending_copy: None,
            pending_move: None,
            pending_copy_other: None,
            pending_link: None,
            pending_permission: None,
            pending_privileged_permission: None,
            rename_confirm: None,
            journal: rcommander_core::journal::Journal::new(),
            batch_rename_panel: None,
            copy_confirm: None,
            move_confirm: None,
            link_confirm: None,
            run_confirm: None,
            privilege_confirm: None,
            pending_open: None,
            config: options.config,
            keymap: options.keymap,
            filter_editing: false,
            command_line: None,
            command_line_with_selection: false,
            git_status: None,
            command_history: CommandHistory::new(),
            pending_command: None,
            pending_shell: None,
            quitting: false,
            read_only: options.read_only,
            running_as_root: options.running_as_root,
            notice: None,
            config_reload_requested: false,
        }
    }

    /// Currently active panel.
    #[must_use]
    pub fn active_panel(&self) -> PanelId {
        self.active_panel
    }

    /// True when dotfiles are shown.
    #[must_use]
    pub fn show_hidden(&self) -> bool {
        self.show_hidden
    }

    /// Current validated keymap, including any successful live reload.
    #[must_use]
    pub fn keymap(&self) -> &Keymap {
        &self.keymap
    }

    /// Takes a pending request to reload the TOML configuration.
    pub fn take_config_reload_request(&mut self) -> bool {
        std::mem::take(&mut self.config_reload_requested)
    }

    /// Applies a newly loaded configuration without changing panel locations.
    pub fn apply_reloaded_config(&mut self, candidate: Config) -> std::result::Result<(), String> {
        candidate.validate().map_err(|error| error.to_string())?;
        let keymap = candidate.keymap().map_err(|error| error.to_string())?;
        self.apply_configuration(candidate, keymap);
        self.set_notice("Configuration reloaded.");
        Ok(())
    }

    /// Recent feedback shown in the status line.
    #[must_use]
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// Columns shown in both panels (feature 008).
    #[must_use]
    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    /// True while the user is typing into the quick filter (feature 009).
    #[must_use]
    pub fn filter_editing(&self) -> bool {
        self.filter_editing
    }

    /// Command line currently being edited, if any (features 165–168).
    #[must_use]
    pub fn command_line(&self) -> Option<&CommandLine> {
        self.command_line.as_ref()
    }

    /// True while the integrated command line owns the keyboard.
    #[must_use]
    pub fn command_line_editing(&self) -> bool {
        self.command_line.is_some()
    }

    /// True when the current command will receive marked or current paths
    /// (features 174–176).
    #[must_use]
    pub fn command_line_with_selection(&self) -> bool {
        self.command_line_with_selection
    }

    /// Command history, kept separate from each panel's directory history.
    #[must_use]
    pub fn command_history(&self) -> &CommandHistory {
        &self.command_history
    }

    /// Takes the pending command-line request for the event loop.
    #[must_use]
    pub fn take_command_request(&mut self) -> Option<CommandRequest> {
        self.pending_command.take()
    }

    /// Takes the pending shell or terminal request for the event loop.
    #[must_use]
    pub fn take_shell_request(&mut self) -> Option<ShellRequest> {
        self.pending_shell.take()
    }

    /// Configured favorite directories (feature 013).
    #[must_use]
    pub fn favorites(&self) -> &[FavoriteDirectory] {
        &self.favorites
    }

    /// True while the favorites overlay is open.
    #[must_use]
    pub fn favorites_open(&self) -> bool {
        self.favorites_open
    }

    /// Selected index in the favorites overlay.
    #[must_use]
    pub fn favorites_cursor(&self) -> usize {
        self.favorites_cursor
    }

    /// True while the remote connections overlay is open (features 120, 123).
    #[must_use]
    pub fn connections_open(&self) -> bool {
        self.connections_open
    }

    /// Selected index in the connections overlay.
    #[must_use]
    pub fn connections_cursor(&self) -> usize {
        self.connections_cursor
    }

    /// Remote connection assigned to a panel, or `None` for local.
    #[must_use]
    pub fn panel_connection(&self, id: PanelId) -> Option<&PanelConnection> {
        self.panel_connections[id.index()].as_ref()
    }

    /// True when the active panel is browsing a remote backend.
    #[must_use]
    pub fn active_panel_is_remote(&self) -> bool {
        self.panel_connections[self.active_panel.index()].is_some()
    }

    /// Active local directory for the background Git status check.
    #[must_use]
    pub fn git_status_directory(&self) -> Option<&Path> {
        if self.active_panel_is_remote() {
            return None;
        }
        self.panel(self.active_panel).current_directory()
    }

    /// Status for the active directory, ignoring results from an old location.
    #[must_use]
    pub fn git_status(&self) -> Option<GitStatusState> {
        let directory = self.git_status_directory()?;
        self.git_status
            .as_ref()
            .filter(|outcome| outcome.directory == directory)
            .map(|outcome| outcome.state)
    }

    /// Applies a worker result only while its directory is still active.
    pub fn apply_git_status(&mut self, outcome: GitStatusOutcome) {
        if self.git_status_directory() == Some(outcome.directory.as_path()) {
            self.git_status = Some(outcome);
        }
    }

    fn panel_is_local_or_notice(&mut self, panel: PanelId, operation: &str) -> bool {
        if self.panel_connections[panel.index()].is_some() {
            self.set_notice(format!(
                "{operation} is only available on local panels; copy the entry to a local panel first."
            ));
            return false;
        }
        true
    }

    fn panels_share_backend(&self, left: PanelId, right: PanelId) -> bool {
        self.panel_connections[left.index()]
            .as_ref()
            .map(|connection| connection.profile_name.as_str())
            == self.panel_connections[right.index()]
                .as_ref()
                .map(|connection| connection.profile_name.as_str())
    }

    /// Takes the pending connection request for the event loop.
    #[must_use]
    pub fn take_connection_request(&mut self) -> Option<ConnectionRequest> {
        self.pending_connection.take()
    }

    /// Applies the result of connecting the selected profile.
    ///
    /// Success assigns the profile label to the panel, clears stale local
    /// undo history and opens the remote root. A failure leaves the panel
    /// unchanged and reports the safe error reason; missing keyrings and
    /// unreachable servers never panic.
    pub fn finish_connection(
        &mut self,
        request: &ConnectionRequest,
        result: std::result::Result<(), String>,
    ) {
        match result {
            Ok(()) => {
                let panel = request.panel;
                let label = connection_label(&request.profile);
                log_operation(
                    OperationKind::Connect,
                    OperationStatus::Succeeded,
                    Vec::new(),
                    Some(&format!("profile '{}'", request.profile.name)),
                );
                self.panel_connections[panel.index()] = Some(PanelConnection {
                    profile_name: request.profile.name.clone(),
                    label: label.clone(),
                });
                self.journal.clear();
                self.batch_rename_panel = None;
                self.panels[panel.index()].reset_directory(Path::new("/"));
                self.notice = Some(format!(
                    "Connected to profile '{}' ({label}).",
                    request.profile.name
                ));
            }
            Err(message) => {
                log_operation(
                    OperationKind::Connect,
                    OperationStatus::Failed,
                    Vec::new(),
                    Some(&format!("profile '{}': {message}", request.profile.name)),
                );
                self.set_notice(format!(
                    "Cannot connect to profile '{}': {message}",
                    request.profile.name
                ));
            }
        }
    }

    /// True while the file information overlay is open (feature 016).
    #[must_use]
    pub fn info_open(&self) -> bool {
        self.info_open
    }

    /// Information about the entry under the active panel's cursor.
    #[must_use]
    pub fn file_info(&self) -> Option<FileInfo> {
        let panel = self.panel(self.active_panel);
        let entry = panel.current_entry(self.show_hidden)?;
        Some(FileInfo::for_entry(entry, panel.current_directory()))
    }

    /// Open search and metadata dialog, if any (features 073–084, 086–089).
    #[must_use]
    pub fn search_dialog(&self) -> Option<&SearchDialog> {
        self.search_dialog.as_ref()
    }

    /// True while the search dialog owns the keyboard.
    #[must_use]
    pub fn search_dialog_open(&self) -> bool {
        self.search_dialog.is_some()
    }

    /// Open one-way synchronization plan review, if any (features 047, 189,
    /// 190).
    #[must_use]
    pub fn sync_dialog(&self) -> Option<&SyncDialog> {
        self.sync_dialog.as_ref()
    }

    /// True while the synchronization plan dialog owns the keyboard.
    #[must_use]
    pub fn sync_dialog_open(&self) -> bool {
        self.sync_dialog.is_some()
    }

    /// Takes the pending background synchronization planning request.
    #[must_use]
    pub fn take_sync_plan_request(&mut self) -> Option<SyncRequest> {
        self.pending_sync_plan.take()
    }

    /// Takes the confirmed synchronization plan awaiting execution.
    #[must_use]
    pub fn take_sync_apply_request(&mut self) -> Option<SyncApplyRequest> {
        self.pending_sync_apply.take()
    }

    /// Virtual results panel, if any (feature 087).
    #[must_use]
    pub fn virtual_panel(&self) -> Option<&VirtualPanel> {
        self.virtual_panel.as_ref()
    }

    /// True while the virtual results panel owns the keyboard.
    #[must_use]
    pub fn virtual_panel_open(&self) -> bool {
        self.virtual_panel.is_some()
    }

    /// Archive browser panel, if any (features 090–093, 095–096, 107).
    #[must_use]
    pub fn archive_panel(&self) -> Option<&ArchivePanel> {
        self.archive_panel.as_ref()
    }

    /// True while the archive browser panel owns the keyboard.
    #[must_use]
    pub fn archive_panel_open(&self) -> bool {
        self.archive_panel.is_some()
    }

    /// True when archive and file writes are refused (feature 198).
    #[must_use]
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// True when the application process is already running with root uid.
    #[must_use]
    pub fn running_as_root(&self) -> bool {
        self.running_as_root
    }

    /// Enables or disables read-only mode for this session.
    pub fn set_read_only(&mut self, read_only: bool) {
        self.read_only = read_only;
    }

    /// Takes the pending background archive request for the event loop.
    #[must_use]
    pub fn take_archive_request(&mut self) -> Option<ArchiveRequest> {
        self.pending_archive_request.take()
    }

    /// Requests a background transfer handled by the event loop.
    ///
    /// Requests are appended to a queue so several transfers never overwrite
    /// each other. The event loop submits them to the worker queue and applies
    /// channel updates non-blockingly.
    pub fn request_transfer(&mut self, task: TransferTask) {
        self.pending_transfers.push_back(task);
        self.notice = None;
    }

    /// Takes the next pending background transfer request for the event loop.
    #[must_use]
    pub fn take_transfer_task(&mut self) -> Option<TransferTask> {
        self.pending_transfers.pop_front()
    }

    /// Number of requested transfers not yet submitted to the queue.
    #[must_use]
    pub fn pending_transfer_count(&self) -> usize {
        self.pending_transfers.len()
    }

    /// Takes a pending copy-to-other-panel request (features 124, 128, 129).
    #[must_use]
    pub fn take_copy_to_other_request(&mut self) -> Option<MoveRequest> {
        self.pending_copy_other.take()
    }

    /// Requests cancellation of the running background transfer.
    pub fn request_transfer_cancel(&mut self) {
        let has_running =
            self.transfer
                .as_ref()
                .is_some_and(TransferDisplay::is_running)
                || self.transfer_queue.values().any(|item| {
                    matches!(item.state, OperationState::Running | OperationState::Paused)
                });
        if has_running {
            self.transfer_cancel_requested = true;
            self.transfer_pause_requested = false;
            self.transfer_resume_requested = false;
            self.notice = Some("Cancelling transfer...".to_owned());
        } else {
            self.set_notice("No transfer is running.");
        }
    }

    /// Takes the pending cancellation request for the event loop.
    #[must_use]
    pub fn take_transfer_cancel_request(&mut self) -> bool {
        std::mem::take(&mut self.transfer_cancel_requested)
    }

    /// Requests pause of the running background transfer at its next safe
    /// checkpoint (feature 185).
    pub fn request_transfer_pause(&mut self) {
        let Some((label, state)) = self
            .active_transfer_item()
            .map(|item| (item.label.clone(), item.state.clone()))
        else {
            self.set_notice("No transfer is running.");
            return;
        };
        match state {
            OperationState::Running => {
                self.transfer_pause_requested = true;
                self.transfer_resume_requested = false;
                self.notice = Some(format!("Pausing transfer {label}..."));
            }
            OperationState::Paused => {
                self.set_notice(format!("Transfer {label} is already paused."));
            }
            OperationState::Queued => {
                self.set_notice(format!(
                    "Transfer {label} is queued and cannot be paused before it starts."
                ));
            }
            OperationState::Completed
            | OperationState::Failed { .. }
            | OperationState::Cancelled => {
                self.set_notice("No transfer is running.");
            }
        }
    }

    /// Takes the pending pause request for the event loop.
    #[must_use]
    pub fn take_transfer_pause_request(&mut self) -> bool {
        std::mem::take(&mut self.transfer_pause_requested)
    }

    /// Requests resume of the paused background transfer (feature 186).
    pub fn request_transfer_resume(&mut self) {
        let Some((label, state)) = self
            .active_transfer_item()
            .map(|item| (item.label.clone(), item.state.clone()))
        else {
            self.set_notice("No transfer is paused.");
            return;
        };
        match state {
            OperationState::Paused => {
                self.transfer_resume_requested = true;
                self.transfer_pause_requested = false;
                self.notice = Some(format!("Resuming transfer {label}..."));
            }
            OperationState::Running => {
                self.set_notice(format!("Transfer {label} is already running."));
            }
            OperationState::Queued => {
                self.set_notice(format!(
                    "Transfer {label} is queued and cannot be resumed before it starts."
                ));
            }
            OperationState::Completed
            | OperationState::Failed { .. }
            | OperationState::Cancelled => {
                self.set_notice("No transfer is paused.");
            }
        }
    }

    /// Takes the pending resume request for the event loop.
    #[must_use]
    pub fn take_transfer_resume_request(&mut self) -> bool {
        std::mem::take(&mut self.transfer_resume_requested)
    }

    /// Visible state of the latest transfer (feature 128).
    #[must_use]
    pub fn transfer(&self) -> Option<&TransferDisplay> {
        self.transfer.as_ref()
    }

    /// Iterates over non-terminal queued operations (feature 184).
    pub fn queue_items(&self) -> impl Iterator<Item = &TransferQueueItem> {
        self.transfer_queue
            .values()
            .filter(|item| !item.state.is_terminal())
    }

    /// Number of queued operations waiting for a worker slot.
    #[must_use]
    pub fn queued_transfer_count(&self) -> usize {
        self.transfer_queue
            .values()
            .filter(|item| item.state == OperationState::Queued)
            .count()
    }

    /// Number of operations currently running.
    #[must_use]
    pub fn running_transfer_count(&self) -> usize {
        self.transfer_queue
            .values()
            .filter(|item| item.state == OperationState::Running)
            .count()
    }

    /// Number of operations paused at a cooperative checkpoint.
    #[must_use]
    pub fn paused_transfer_count(&self) -> usize {
        self.transfer_queue
            .values()
            .filter(|item| item.state == OperationState::Paused)
            .count()
    }

    /// Identifier of the currently running or paused operation, if any.
    #[must_use]
    pub fn active_transfer_id(&self) -> Option<OperationId> {
        self.active_transfer_id.or_else(|| {
            self.transfer_queue
                .values()
                .find(|item| matches!(item.state, OperationState::Running | OperationState::Paused))
                .map(|item| item.id)
        })
    }

    fn active_transfer_item(&self) -> Option<&TransferQueueItem> {
        self.active_transfer_id
            .and_then(|id| self.transfer_queue.get(&id))
            .or_else(|| {
                self.transfer_queue
                    .values()
                    .find(|item| {
                        matches!(item.state, OperationState::Running | OperationState::Paused)
                    })
                    .or_else(|| {
                        self.transfer_queue
                            .values()
                            .find(|item| item.state == OperationState::Queued)
                    })
            })
    }

    /// Creates the running display before the worker is spawned.
    pub fn begin_transfer(&mut self, label: impl Into<String>) {
        self.transfer = Some(TransferDisplay {
            label: label.into(),
            progress: TransferProgress::default(),
            outcome: None,
            queue_id: None,
        });
        self.notice = None;
    }

    /// Applies one queue event (state, progress or final outcome) without
    /// blocking the event loop (feature 184).
    pub fn apply_transfer_queue_event(
        &mut self,
        event: QueueEvent<TransferProgress, TransferReport>,
    ) {
        match event {
            QueueEvent::StateChanged { id, label, state } => {
                let previous = self.transfer_queue.get(&id).map(|item| item.state.clone());
                if state.is_terminal() {
                    if let Some(item) = self.transfer_queue.get_mut(&id) {
                        item.state = state;
                    }
                    if self.active_transfer_id == Some(id) {
                        self.active_transfer_id = None;
                    }
                } else {
                    if matches!(state, OperationState::Running) {
                        self.active_transfer_id = Some(id);
                        let current = self.transfer.as_ref().is_some_and(|display| {
                            display.is_running() && display.queue_id == Some(id)
                        });
                        if !current {
                            self.transfer = Some(TransferDisplay {
                                label: label.clone(),
                                progress: TransferProgress::default(),
                                outcome: None,
                                queue_id: Some(id),
                            });
                            self.notice = None;
                        }
                    }
                    if state == OperationState::Paused
                        && previous.as_ref() != Some(&OperationState::Paused)
                    {
                        self.notice = Some(format!(
                            "Transfer {label} paused at a safe checkpoint; staging is preserved."
                        ));
                    } else if state == OperationState::Running
                        && previous == Some(OperationState::Paused)
                    {
                        self.notice = Some(format!("Transfer {label} resumed."));
                    }
                    self.transfer_queue
                        .insert(id, TransferQueueItem { id, label, state });
                }
            }
            QueueEvent::Progress { id, progress } => {
                if let Some(display) = self.transfer.as_mut()
                    && display.queue_id == Some(id)
                {
                    display.progress = progress;
                }
            }
            QueueEvent::Finished { id, outcome } => {
                let queued_label = self.transfer_queue.remove(&id).map(|item| item.label);
                if self.active_transfer_id == Some(id) {
                    self.active_transfer_id = None;
                }
                self.transfer_pause_requested = false;
                self.transfer_resume_requested = false;
                let display_label = self
                    .transfer
                    .as_ref()
                    .filter(|display| display.queue_id == Some(id))
                    .map(|display| display.label.clone());
                let label = display_label
                    .or(queued_label)
                    .unwrap_or_else(|| "transfer".to_owned());
                if self
                    .transfer
                    .as_ref()
                    .is_none_or(|display| display.queue_id != Some(id))
                {
                    self.transfer = Some(TransferDisplay {
                        label,
                        progress: TransferProgress::default(),
                        outcome: None,
                        queue_id: Some(id),
                    });
                }
                self.apply_transfer_update(TransferUpdate::Finished(outcome.into()));
            }
        }
    }

    /// Applies one channel update from the transfer worker.
    pub fn apply_transfer_update(&mut self, update: TransferUpdate) {
        match update {
            TransferUpdate::Progress(progress) => {
                if let Some(display) = self.transfer.as_mut() {
                    display.progress = progress;
                }
            }
            TransferUpdate::Finished(outcome) => {
                let completed = matches!(outcome, TransferOutcome::Completed(_));
                let (status, detail) = match &outcome {
                    TransferOutcome::Completed(report) => (
                        OperationStatus::Succeeded,
                        format!("{} file(s), {} byte(s)", report.files, report.bytes),
                    ),
                    TransferOutcome::Cancelled => {
                        (OperationStatus::Cancelled, "cancelled".to_owned())
                    }
                    TransferOutcome::Failed(error) => (OperationStatus::Failed, error.clone()),
                };
                log_operation(OperationKind::Transfer, status, Vec::new(), Some(&detail));
                let label = self
                    .transfer
                    .as_ref()
                    .map(|display| display.label.clone())
                    .unwrap_or_else(|| "transfer".to_owned());
                if let Some(display) = self.transfer.as_mut() {
                    display.outcome = Some(outcome.clone());
                }
                let message = match outcome {
                    TransferOutcome::Completed(TransferReport { files, bytes, .. }) => format!(
                        "Transfer {label} completed: {files} file(s), {}.",
                        crate::columns::size_label(bytes)
                    ),
                    TransferOutcome::Cancelled => {
                        format!(
                            "Transfer {label} cancelled; source and previous target are unchanged."
                        )
                    }
                    TransferOutcome::Failed(error) => {
                        format!("Transfer {label} failed: {error}")
                    }
                };
                match self.transfer.as_ref().and_then(|display| display.outcome()) {
                    Some(TransferOutcome::Failed(_)) => self.set_notice(message),
                    _ => {
                        self.notice = Some(message);
                    }
                }
                if completed {
                    self.refresh_panels();
                }
            }
        }
    }

    /// Reports a transfer worker that could not start or ended without a result.
    pub fn finish_transfer_failure(&mut self, message: impl Into<String>) {
        let message = message.into();
        log_operation(
            OperationKind::Transfer,
            OperationStatus::Failed,
            Vec::new(),
            Some(&message),
        );
        let display = self.transfer.get_or_insert_with(|| TransferDisplay {
            label: "transfer".to_owned(),
            progress: TransferProgress::default(),
            outcome: None,
            queue_id: None,
        });
        display.outcome = Some(TransferOutcome::Failed(message.clone()));
        self.set_notice(format!("Transfer failed: {message}"));
    }

    /// Active quick preview, if any (feature 015).
    #[must_use]
    pub fn quick_preview(&self) -> Option<&QuickPreview> {
        self.quick_preview.as_ref()
    }

    /// True while the quick preview is shown in the other panel.
    #[must_use]
    pub fn quick_preview_open(&self) -> bool {
        self.quick_preview.is_some()
    }

    /// Takes the pending background search request for the event loop.
    #[must_use]
    pub fn take_search_request(&mut self) -> Option<SearchRequest> {
        self.pending_search.take()
    }

    /// Open command palette, if any (feature 003).
    #[must_use]
    pub fn palette(&self) -> Option<&CommandPalette> {
        self.palette.as_ref()
    }

    /// True while the command palette owns the keyboard.
    #[must_use]
    pub fn palette_open(&self) -> bool {
        self.palette.is_some()
    }

    /// True while keyboard shortcut help owns the keyboard.
    #[must_use]
    pub fn help_open(&self) -> bool {
        self.help_open
    }

    /// Current scroll offset of keyboard shortcut help.
    #[must_use]
    pub fn help_scroll(&self) -> usize {
        self.help_scroll
    }

    /// Open mouse context menu, if any (feature 020).
    #[must_use]
    pub fn context_menu(&self) -> Option<&ContextMenu> {
        self.context_menu.as_ref()
    }

    /// Open configuration dialog, if any (feature 164).
    #[must_use]
    pub fn config_dialog(&self) -> Option<&ConfigDialog> {
        self.config_dialog.as_ref()
    }

    /// True while the configuration dialog owns the keyboard.
    #[must_use]
    pub fn config_dialog_open(&self) -> bool {
        self.config_dialog.is_some()
    }

    /// Open selection-pattern dialog, if any (features 034 and 036).
    #[must_use]
    pub fn selection_dialog(&self) -> Option<&SelectionDialog> {
        self.selection_dialog.as_ref()
    }

    /// True while the selection-pattern dialog owns the keyboard.
    #[must_use]
    pub fn selection_dialog_open(&self) -> bool {
        self.selection_dialog.is_some()
    }

    /// Open creation dialog, if any (features 026 and 027).
    #[must_use]
    pub fn create_dialog(&self) -> Option<&CreateDialog> {
        self.create_dialog.as_ref()
    }

    /// True while the creation dialog owns the keyboard.
    #[must_use]
    pub fn create_dialog_open(&self) -> bool {
        self.create_dialog.is_some()
    }

    /// Takes the pending creation request for the event loop.
    #[must_use]
    pub fn take_create_request(&mut self) -> Option<CreateRequest> {
        self.pending_create.take()
    }

    /// Open permanent-deletion confirmation, if any (features 030 and 032).
    #[must_use]
    pub fn delete_dialog(&self) -> Option<&DeleteDialog> {
        self.delete_dialog.as_ref()
    }

    /// True while permanent-deletion confirmation owns the keyboard.
    #[must_use]
    pub fn delete_dialog_open(&self) -> bool {
        self.delete_dialog.is_some()
    }

    /// Takes the pending deletion request for the event loop.
    #[must_use]
    pub fn take_delete_request(&mut self) -> Option<DeleteRequest> {
        self.pending_delete.take()
    }

    /// Open rename dialog, if any (feature 025).
    #[must_use]
    pub fn rename_dialog(&self) -> Option<&RenameDialog> {
        self.rename_dialog.as_ref()
    }

    /// True while the rename dialog owns the keyboard.
    #[must_use]
    pub fn rename_dialog_open(&self) -> bool {
        self.rename_dialog.is_some()
    }

    /// Open batch rename dialog, if any (features 051–072).
    #[must_use]
    pub fn batch_rename_dialog(&self) -> Option<&BatchRenameDialog> {
        self.batch_rename_dialog.as_ref()
    }

    /// True while the batch rename dialog owns the keyboard.
    #[must_use]
    pub fn batch_rename_dialog_open(&self) -> bool {
        self.batch_rename_dialog.is_some()
    }

    /// Takes the pending batch rename request for the event loop.
    #[must_use]
    pub fn take_batch_rename_request(&mut self) -> Option<BatchRenameRequest> {
        self.pending_batch_rename.take()
    }

    /// Takes the pending undo request for the event loop.
    #[must_use]
    pub fn take_undo_request(&mut self) -> Option<BatchUndoRequest> {
        self.pending_undo.take()
    }

    /// Open replacement confirmation, if any.
    #[must_use]
    pub fn rename_confirm(&self) -> Option<&ConfirmDialog> {
        self.rename_confirm.as_ref().map(|pending| &pending.dialog)
    }

    /// True while a replacement confirmation owns the keyboard.
    #[must_use]
    pub fn rename_confirm_open(&self) -> bool {
        self.rename_confirm.is_some()
    }

    /// Takes the pending rename request for the event loop.
    #[must_use]
    pub fn take_rename_request(&mut self) -> Option<RenameRequest> {
        self.pending_rename.take()
    }

    /// Open copy dialog, if any (feature 023).
    #[must_use]
    pub fn copy_dialog(&self) -> Option<&CopyDialog> {
        self.copy_dialog.as_ref()
    }

    /// True while the copy dialog owns the keyboard.
    #[must_use]
    pub fn copy_dialog_open(&self) -> bool {
        self.copy_dialog.is_some()
    }

    /// Open copy replacement confirmation, if any.
    #[must_use]
    pub fn copy_confirm(&self) -> Option<&ConfirmDialog> {
        self.copy_confirm.as_ref().map(|pending| &pending.dialog)
    }

    /// True while a copy replacement confirmation owns the keyboard.
    #[must_use]
    pub fn copy_confirm_open(&self) -> bool {
        self.copy_confirm.is_some()
    }

    /// Open move replacement confirmation, if any.
    #[must_use]
    pub fn move_confirm(&self) -> Option<&ConfirmDialog> {
        self.move_confirm.as_ref().map(|pending| &pending.dialog)
    }

    /// True while a move replacement confirmation owns the keyboard.
    #[must_use]
    pub fn move_confirm_open(&self) -> bool {
        self.move_confirm.is_some()
    }

    /// Open broken-symbolic-link confirmation, if any.
    #[must_use]
    pub fn link_confirm(&self) -> Option<&ConfirmDialog> {
        self.link_confirm.as_ref().map(|pending| &pending.dialog)
    }

    /// True while a broken-symbolic-link confirmation owns the keyboard.
    #[must_use]
    pub fn link_confirm_open(&self) -> bool {
        self.link_confirm.is_some()
    }

    /// Open link dialog, if any (features 041 and 042).
    #[must_use]
    pub fn link_dialog(&self) -> Option<&LinkDialog> {
        self.link_dialog.as_ref()
    }

    /// True while the link dialog owns the keyboard.
    #[must_use]
    pub fn link_dialog_open(&self) -> bool {
        self.link_dialog.is_some()
    }

    /// Takes the pending link request for the event loop.
    #[must_use]
    pub fn take_link_request(&mut self) -> Option<LinkRequest> {
        self.pending_link.take()
    }

    /// Open permission or ownership dialog, if any (features 043 and 044).
    #[must_use]
    pub fn permission_dialog(&self) -> Option<&PermissionDialog> {
        self.permission_dialog.as_ref()
    }

    /// True while a permission or ownership dialog owns the keyboard.
    #[must_use]
    pub fn permission_dialog_open(&self) -> bool {
        self.permission_dialog.is_some()
    }

    /// Takes the pending permission request for the event loop.
    #[must_use]
    pub fn take_permission_request(&mut self) -> Option<PermissionRequest> {
        self.pending_permission.take()
    }

    /// Takes an approved one-operation privileged permission request.
    #[must_use]
    pub fn take_privileged_permission_request(&mut self) -> Option<PermissionRequest> {
        self.pending_privileged_permission.take()
    }

    /// Offers a second, exact-target confirmation after a local permission
    /// change was denied by the current user.
    pub(crate) fn offer_privileged_permission(
        &mut self,
        request: PermissionRequest,
        reason: &str,
    ) -> bool {
        if self.read_only || self.running_as_root || self.panel_connection(request.panel).is_some()
        {
            return false;
        }

        let operation = permission_sudo_description(&request);
        self.privilege_confirm = Some(PrivilegeConfirmation {
            dialog: ConfirmDialog::new(
                "Run one operation with sudo?",
                format!(
                    "{operation} on {:?} was denied: {reason}. Confirm to retry this operation with sudo.",
                    request.target
                ),
            ),
            request,
        });
        self.notice = None;
        true
    }

    /// Privileged permission confirmation, if one is waiting.
    #[must_use]
    pub fn privilege_confirm(&self) -> Option<&ConfirmDialog> {
        self.privilege_confirm
            .as_ref()
            .map(|confirmation| &confirmation.dialog)
    }

    /// True while the one-operation sudo confirmation owns the keyboard.
    #[must_use]
    pub fn privilege_confirm_open(&self) -> bool {
        self.privilege_confirm.is_some()
    }

    /// Open confirmation for running an executable, if any.
    #[must_use]
    pub fn run_confirm(&self) -> Option<&ConfirmDialog> {
        self.run_confirm.as_ref().map(|pending| &pending.dialog)
    }

    /// True while an executable-run confirmation owns the keyboard.
    #[must_use]
    pub fn run_confirm_open(&self) -> bool {
        self.run_confirm.is_some()
    }

    /// Takes the pending external open request for the event loop.
    #[must_use]
    pub fn take_open_request(&mut self) -> Option<OpenRequest> {
        self.pending_open.take()
    }

    /// True while any replacement or execution confirmation owns the keyboard.
    #[must_use]
    pub fn confirm_open(&self) -> bool {
        self.rename_confirm.is_some()
            || self.copy_confirm.is_some()
            || self.move_confirm.is_some()
            || self.link_confirm.is_some()
            || self.run_confirm.is_some()
            || self.privilege_confirm.is_some()
    }

    /// Takes the pending copy request for the event loop.
    #[must_use]
    pub fn take_copy_request(&mut self) -> Option<CopyRequest> {
        self.pending_copy.take()
    }

    /// Takes the pending move request for the event loop.
    #[must_use]
    pub fn take_move_request(&mut self) -> Option<MoveRequest> {
        self.pending_move.take()
    }

    /// Effective configuration currently used by the shell.
    #[must_use]
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Configured upper bound for simultaneously running transfers (feature
    /// 187).
    #[must_use]
    pub fn transfer_concurrency(&self) -> usize {
        self.config.transfers.concurrency.max(1)
    }

    /// Reads a panel.
    #[must_use]
    pub fn panel(&self, id: PanelId) -> &Panel {
        &self.panels[id.index()]
    }

    /// Mutable access to a panel, used by later stages to fill in listings.
    pub fn panel_mut(&mut self, id: PanelId) -> &mut Panel {
        &mut self.panels[id.index()]
    }

    /// Makes the other panel active (feature 002).
    pub fn switch_panel(&mut self) {
        self.active_panel = self.active_panel.other();
        self.notice = None;
    }

    /// Activates a specific panel.
    pub fn set_active_panel(&mut self, id: PanelId) {
        self.active_panel = id;
    }

    /// Starts both panels in `directory` and requests their listings.
    pub fn start_both(&mut self, directory: &Path) {
        for id in PanelId::ALL {
            self.panels[id.index()].visit_directory(directory);
        }
        self.notice = None;
    }

    /// Takes pending directory listings for both panels.
    ///
    /// The event loop feeds each request to the backend and applies the
    /// result, so the state itself stays independent of the terminal and of
    /// filesystem I/O.
    #[must_use]
    pub fn take_listing_requests(&mut self) -> Vec<(PanelId, PathBuf)> {
        let mut requests = Vec::new();
        for id in PanelId::ALL {
            if let Some(path) = self.panels[id.index()].take_listing_request() {
                requests.push((id, path));
            }
        }
        requests
    }

    /// Applies a listing that still belongs to the panel's current directory.
    pub fn apply_listing(&mut self, id: PanelId, directory: &Path, entries: Vec<PanelEntry>) {
        let show_hidden = self.show_hidden;
        let remote = self.panel_connections[id.index()].is_some();
        let mut entries = entries;
        if !remote {
            for entry in &mut entries {
                if entry.is_directory() {
                    if let Some(size) = self.directory_sizes.get(&entry.path) {
                        entry.size = Some(*size);
                    }
                }
            }
        }
        let panel = &mut self.panels[id.index()];
        if panel.apply_listing(directory, entries) {
            // A pending focus marks a listing caused by a successful
            // creation; keep its confirmation notice visible.
            match panel.take_focus_request() {
                Some(path) => {
                    panel.focus_path(&path, show_hidden);
                }
                None => self.notice = None,
            }
        }
    }

    /// Reports a failed listing without disturbing the other panel.
    pub fn set_listing_error(&mut self, id: PanelId, directory: &Path, error: &CoreError) {
        if self.panels[id.index()].is_current_directory(directory) {
            self.set_notice(format!("Cannot read {}: {error}", directory.display()));
        }
    }

    /// Requests a fresh listing for both panels.
    pub fn refresh_panels(&mut self) {
        for id in PanelId::ALL {
            self.panels[id.index()].request_reload();
        }
    }

    /// Updates panel heights after a resize or at startup.
    ///
    /// The renderer and the mouse hit test both use the same geometry, so
    /// clicks always land on the row the user sees.
    pub fn set_viewport(&mut self, area: Rect) {
        let (panels, _) = geometry::split(area);
        let areas = geometry::panel_areas(panels);

        for (index, id) in PanelId::ALL.iter().enumerate() {
            let rows = geometry::inner(areas[index]).height;
            self.panels[id.index()].set_visible_rows(rows);
            self.panels[id.index()].reconcile(self.show_hidden);
        }
        if let Some(panel) = self.virtual_panel.as_mut() {
            panel.set_visible_rows(area.height.min(20).saturating_sub(4).max(1));
        }
        if let Some(panel) = self.archive_panel.as_mut() {
            panel.set_visible_rows(area.height.min(20).saturating_sub(4).max(1));
        }
    }

    /// Requests shutdown.
    pub fn quit(&mut self) {
        self.quitting = true;
    }

    /// True when the event loop should stop.
    #[must_use]
    pub fn is_quitting(&self) -> bool {
        self.quitting
    }

    /// Applies a configured action.
    ///
    /// Actions whose feature is not implemented yet leave an honest notice in
    /// the status line instead of pretending to work. Modals (palette,
    /// context menu, favorites, file info) consume actions before they reach
    /// the panels; `Cancel` ends the application when no modal owns it.
    pub fn handle_action(&mut self, action: Action) {
        if action == Action::ReloadConfiguration {
            self.config_reload_requested = true;
            return;
        }

        if self.command_line.is_some() {
            if matches!(action, Action::Cancel | Action::CommandLine) {
                self.cancel_command_line();
            }
            return;
        }

        if self.help_open {
            if action == Action::Cancel {
                self.help_open = false;
                self.help_scroll = 0;
            }
            return;
        }

        if self.palette.is_some() {
            if matches!(action, Action::Cancel | Action::CommandPalette) {
                self.palette = None;
                self.notice = None;
            }
            return;
        }

        if self.sync_dialog.is_some() {
            if matches!(action, Action::Cancel) {
                self.cancel_sync_dialog();
            }
            return;
        }

        if self.search_dialog.is_some() {
            if matches!(action, Action::Cancel) {
                self.search_dialog = None;
                self.notice = None;
            }
            return;
        }

        if self.archive_panel.is_some() {
            match action {
                Action::Cancel => {
                    self.archive_panel = None;
                    self.notice = None;
                }
                Action::CommandPalette => self.open_palette(),
                Action::ExtractArchive => self.start_extract_archive(),
                Action::CreateArchive => self.start_create_archive(),
                Action::AddToArchive => self.start_add_to_archive(),
                Action::TestArchive => self.start_test_archive(),
                _ => {}
            }
            return;
        }

        if self.virtual_panel.is_some() {
            if matches!(action, Action::Cancel) {
                self.virtual_panel = None;
                self.notice = None;
            }
            return;
        }

        if self.quick_preview.is_some() {
            match action {
                Action::QuickPreview | Action::Cancel => {
                    self.close_quick_preview();
                    return;
                }
                _ => self.quick_preview = None,
            }
        }

        if self.context_menu.is_some() {
            self.handle_context_menu_action(action);
            return;
        }

        if self.connections_open {
            self.handle_connections_action(action);
            return;
        }

        if self.favorites_open {
            self.handle_favorites_action(action);
            return;
        }

        if self.info_open {
            match action {
                Action::Cancel | Action::FileInfo => {
                    self.info_open = false;
                    self.notice = None;
                }
                _ => {}
            }
            return;
        }

        if self.config_dialog.is_some() {
            self.handle_config_dialog_action(action);
            return;
        }

        if self.selection_dialog.is_some() {
            if matches!(action, Action::Cancel) {
                self.selection_dialog = None;
                self.notice = None;
            }
            return;
        }

        if self.create_dialog.is_some() {
            if matches!(action, Action::Cancel) {
                self.cancel_create_dialog();
            }
            return;
        }

        if self.delete_dialog.is_some() {
            if matches!(action, Action::Cancel) {
                self.cancel_delete_dialog();
            }
            return;
        }

        if self.rename_confirm.is_some() {
            if matches!(action, Action::Cancel) {
                self.cancel_rename_confirmation();
            }
            return;
        }

        if self.copy_confirm.is_some() {
            if matches!(action, Action::Cancel) {
                self.cancel_copy_confirmation();
            }
            return;
        }

        if self.move_confirm.is_some() {
            if matches!(action, Action::Cancel) {
                self.cancel_move_confirmation();
            }
            return;
        }

        if self.link_confirm.is_some() {
            if matches!(action, Action::Cancel) {
                self.cancel_link_confirmation();
            }
            return;
        }

        if self.run_confirm.is_some() {
            if matches!(action, Action::Cancel) {
                self.run_confirm = None;
                self.set_notice("Execution cancelled; nothing was run.");
            }
            return;
        }

        if self.privilege_confirm.is_some() {
            if matches!(action, Action::Cancel) {
                self.privilege_confirm = None;
                self.set_notice("Sudo request cancelled; nothing was changed.");
            }
            return;
        }

        if self.rename_dialog.is_some() {
            if matches!(action, Action::Cancel) {
                self.cancel_rename_dialog();
            }
            return;
        }

        if self.copy_dialog.is_some() {
            if matches!(action, Action::Cancel) {
                self.cancel_copy_dialog();
            }
            return;
        }

        if self.link_dialog.is_some() {
            if matches!(action, Action::Cancel) {
                self.cancel_link_dialog();
            }
            return;
        }

        if self.permission_dialog.is_some() {
            if matches!(action, Action::Cancel) {
                self.cancel_permission_dialog();
            }
            return;
        }

        if self.batch_rename_dialog.is_some() {
            if matches!(action, Action::Cancel) {
                self.cancel_batch_rename_dialog();
            }
            return;
        }

        match action {
            Action::SwitchPanel => self.switch_panel(),
            Action::MoveUp => self.move_active(Motion::Up),
            Action::MoveDown => self.move_active(Motion::Down),
            Action::MovePageUp => self.move_active(Motion::PageUp),
            Action::MovePageDown => self.move_active(Motion::PageDown),
            Action::MoveHome => self.move_active(Motion::Home),
            Action::MoveEnd => self.move_active(Motion::End),
            Action::ToggleSelection => {
                let show_hidden = self.show_hidden;
                self.active_panel_mut().toggle_mark(show_hidden);
                self.notice = None;
            }
            Action::ToggleHidden => self.toggle_hidden(),
            Action::CycleSort => self.cycle_sort(),
            Action::QuickFilter => self.start_filter(),
            Action::HistoryBack => self.history_back(),
            Action::HistoryForward => self.history_forward(),
            Action::ShowFavorites => self.open_favorites(),
            Action::FileInfo => self.show_file_info(),
            Action::Search => self.open_search_dialog(),
            Action::QuickPreview => self.open_quick_preview(),
            Action::SelectByMask => self.open_selection_dialog(SelectionMode::Mask),
            Action::SelectByRegex => self.open_selection_dialog(SelectionMode::Regex),
            Action::InvertSelection => self.invert_selection(),
            Action::ConfigDialog => self.open_config_dialog(),
            Action::ReloadConfiguration => {}
            Action::CommandPalette => self.open_palette(),
            Action::KeyboardHelp => self.open_keyboard_help(),
            Action::CommandLine => self.start_command_line(false),
            Action::RunCommandWithSelection => self.start_command_line(true),
            Action::Shell => self.start_shell(ShellKind::Default),
            Action::Bash => self.start_shell(ShellKind::Bash),
            Action::Zsh => self.start_shell(ShellKind::Zsh),
            Action::OpenTerminal => self.start_shell(ShellKind::Terminal),
            Action::Open => self.open_current(),
            Action::ExtractArchive => self.start_extract_archive(),
            Action::CreateArchive => self.start_create_archive(),
            Action::AddToArchive => self.start_add_to_archive(),
            Action::TestArchive => self.start_test_archive(),
            Action::Edit => self.edit_current(),
            Action::Run => self.start_run(),
            Action::ParentDirectory => self.go_parent(),
            Action::CreateFile => self.open_create_dialog(CreateKind::File),
            Action::CreateDirectory => self.open_create_dialog(CreateKind::Directory),
            Action::Rename => self.open_rename_dialog(),
            Action::BatchRename => self.open_batch_rename_dialog(),
            Action::Undo => self.start_undo(),
            Action::Copy => self.open_copy_dialog(Action::Copy),
            Action::CopyName => self.open_copy_dialog(Action::CopyName),
            Action::CopyPath => self.open_copy_dialog(Action::CopyPath),
            Action::CopyMarked => self.open_copy_dialog(Action::CopyMarked),
            Action::Move => self.start_move(),
            Action::Delete => self.start_delete(),
            Action::Symlink => self.open_link_dialog(LinkKind::Symbolic),
            Action::Hardlink => self.open_link_dialog(LinkKind::Hard),
            Action::Chmod => self.open_permission_dialog(PermissionKind::Mode),
            Action::Chown => self.open_permission_dialog(PermissionKind::Owner),
            Action::ShowConnections => self.open_connections(),
            Action::CopyToOtherPanel => self.start_copy_to_other(),
            Action::CancelTransfer => self.request_transfer_cancel(),
            Action::PauseTransfer => self.request_transfer_pause(),
            Action::ResumeTransfer => self.request_transfer_resume(),
            Action::SynchronizeDirectories => self.start_sync_plan(),
            Action::Cancel => self.quit(),
        }
    }

    fn open_keyboard_help(&mut self) {
        self.help_open = true;
        self.help_scroll = 0;
        self.notice = None;
    }

    /// Applies one keyboard-help navigation input.
    pub fn handle_help_input(&mut self, input: crate::input::HelpInput) -> bool {
        use crate::input::HelpInput;
        match input {
            HelpInput::Cancel => {
                self.help_open = false;
                self.help_scroll = 0;
            }
            HelpInput::Up => self.help_scroll = self.help_scroll.saturating_sub(1),
            HelpInput::Down => self.help_scroll = self.help_scroll.saturating_add(1),
            HelpInput::Home => self.help_scroll = 0,
        }
        true
    }

    fn open_current(&mut self) {
        let show_hidden = self.show_hidden;
        let entry = self.panels[self.active_panel.index()]
            .current_entry(show_hidden)
            .cloned();

        match entry {
            None => self.set_notice("There is no entry to open."),
            Some(entry) if entry.is_directory() => {
                self.active_panel_mut().visit_directory(entry.path);
                self.notice = None;
            }
            Some(_) if self.active_panel_is_remote() => {
                self.set_notice(
                    "Remote files cannot be opened with local applications; copy the file to a local panel first.",
                );
            }
            Some(entry) if entry.kind == EntryKind::Executable => {
                self.set_notice("Executable files are not run automatically; use Run and confirm.");
            }
            Some(entry) => {
                // Feature 161: an explicit association overrides the system
                // MIME default and internal archive detection; without one GIO
                // (or the archive panel) remains the default.
                if let Some(action) = self.config.association_action_for_path(&entry.path) {
                    let action_id = action.id.clone();
                    self.queue_custom_action(&action_id, entry.path);
                    return;
                }
                if entry.kind == EntryKind::Archive {
                    self.open_archive_path(&entry.path);
                    return;
                }
                // Feature 107: detect archive content even without a known
                // extension before handing the file to GIO.
                if entry.kind == EntryKind::Regular && detect_format(&entry.path).is_ok() {
                    self.open_archive_path(&entry.path);
                    return;
                }
                self.pending_open = Some(OpenRequest {
                    kind: OpenKind::System,
                    path: entry.path,
                    custom_action: None,
                });
                self.notice = None;
            }
        }
    }

    /// Lists a validated archive and opens it in the virtual archive panel.
    fn open_archive_path(&mut self, path: &Path) {
        let format = match detect_format(path) {
            Ok(format) => format,
            Err(error) => {
                self.set_notice(format!("Cannot open archive {}: {error}", path.display()));
                return;
            }
        };
        let entries = match archive_entries(path, format, &ArchiveLimits::default()) {
            Ok(entries) => entries,
            Err(error) => {
                self.set_notice(format!("Cannot open archive {}: {error}", path.display()));
                return;
            }
        };
        let mut panel = ArchivePanel::new(path.to_path_buf(), format, entries, self.active_panel);
        panel.set_visible_rows(14);
        self.archive_panel = Some(panel);
        self.virtual_panel = None;
        self.palette = None;
        self.context_menu = None;
        self.notice = None;
    }

    /// Requests the configured external editor for the selected file (feature 132).
    fn edit_current(&mut self) {
        if !self.allow_write("external editor") {
            return;
        }
        let show_hidden = self.show_hidden;
        let entry = self.panels[self.active_panel.index()]
            .current_entry(show_hidden)
            .cloned();

        match entry {
            None => self.set_notice("There is no entry to edit."),
            Some(entry) if entry.is_directory() => {
                self.set_notice("Directories cannot be opened in the external editor.");
            }
            Some(_) if self.active_panel_is_remote() => {
                self.set_notice(
                    "Remote files cannot be opened in a local editor; copy the file to a local panel first.",
                );
            }
            Some(entry) => {
                self.pending_open = Some(OpenRequest {
                    kind: OpenKind::Editor,
                    path: entry.path,
                    custom_action: None,
                });
                self.notice = None;
            }
        }
    }

    /// Queues a configured custom action for the current entry or directory
    /// (features 159–161).
    fn start_custom_action(&mut self, action_id: &str) {
        let show_hidden = self.show_hidden;
        let panel = &self.panels[self.active_panel.index()];
        let target = panel
            .current_entry(show_hidden)
            .map(|entry| entry.path.clone())
            .or_else(|| panel.current_directory().map(Path::to_path_buf));
        match target {
            Some(path) => self.queue_custom_action(action_id, path),
            None => self.set_notice("There is no entry or directory for this custom action."),
        }
    }

    /// Validates a custom action request and hands it to the event loop.
    fn queue_custom_action(&mut self, action_id: &str, path: PathBuf) {
        if self.config.custom_action(action_id).is_none() {
            self.set_notice(format!("Custom action '{action_id}' is not configured."));
            return;
        }
        if !self.allow_write("running custom actions") {
            return;
        }
        if self.active_panel_is_remote() {
            self.set_notice(
                "Remote entries cannot be passed to local custom actions; copy the file to a local panel first.",
            );
            return;
        }
        self.pending_open = Some(OpenRequest {
            kind: OpenKind::Custom,
            path,
            custom_action: Some(action_id.to_owned()),
        });
        self.notice = None;
    }

    /// Executes a command selected in the palette or context menu.
    fn execute_command(&mut self, command: Command) {
        match command {
            Command::Action(action) => self.handle_action(action),
            Command::CustomAction(action_id) => self.start_custom_action(&action_id),
        }
    }

    /// Opens the explicit confirmation for running an executable.
    fn start_run(&mut self) {
        if !self.allow_write("running executables") {
            return;
        }
        let show_hidden = self.show_hidden;
        let entry = self.panels[self.active_panel.index()]
            .current_entry(show_hidden)
            .cloned();

        match entry {
            None => self.set_notice("There is no entry to run."),
            Some(entry) if entry.is_directory() => {
                self.set_notice("Directories cannot be run as executables.");
            }
            Some(_) if self.active_panel_is_remote() => {
                self.set_notice("Remote files cannot be run as local executables.");
            }
            Some(entry) if entry.kind != EntryKind::Executable => {
                self.set_notice("Only executable files can be run.");
            }
            Some(entry) => {
                self.run_confirm = Some(RunConfirmation {
                    dialog: ConfirmDialog::new(
                        "Run executable?",
                        format!(
                            "Run '{}' as a program? It can modify or delete your files.",
                            entry.path.display()
                        ),
                    ),
                    path: entry.path,
                });
                self.notice = None;
            }
        }
    }

    fn go_parent(&mut self) {
        let parent = self.panels[self.active_panel.index()]
            .current_directory()
            .and_then(Path::parent)
            .map(Path::to_path_buf);

        match parent {
            Some(parent) => {
                self.active_panel_mut().visit_directory(parent);
                self.notice = None;
            }
            None => self.set_notice("Already at the root directory."),
        }
    }

    fn open_selection_dialog(&mut self, mode: SelectionMode) {
        self.selection_dialog = Some(SelectionDialog::new(mode));
        self.notice = None;
    }

    /// Applies one selection-pattern keystroke.
    ///
    /// Returns false when the dialog is not open, so the caller can fall back
    /// to the configured keymap.
    pub fn handle_selection_input(&mut self, input: FilterInput) -> bool {
        if self.selection_dialog.is_none() {
            return false;
        }

        match input {
            FilterInput::Char(character) => {
                if let Some(dialog) = self.selection_dialog.as_mut() {
                    dialog.push(character);
                }
            }
            FilterInput::Backspace => {
                if let Some(dialog) = self.selection_dialog.as_mut() {
                    dialog.backspace();
                }
            }
            FilterInput::Confirm => self.apply_selection_dialog(),
            FilterInput::Cancel => {
                self.selection_dialog = None;
                self.notice = None;
            }
        }

        true
    }

    fn apply_selection_dialog(&mut self) {
        let Some(dialog) = self.selection_dialog.as_ref() else {
            return;
        };
        let matcher = match dialog.matcher() {
            Ok(matcher) => matcher,
            Err(message) => {
                if let Some(dialog) = self.selection_dialog.as_mut() {
                    dialog.set_error(message);
                }
                return;
            }
        };

        let show_hidden = self.show_hidden;
        let count = self
            .active_panel_mut()
            .mark_matching_os(show_hidden, |name| {
                name.to_str().is_some_and(|text| matcher.is_match(text))
            });
        self.selection_dialog = None;
        self.notice = Some(if count == 0 {
            "No visible entry matches.".to_owned()
        } else {
            format!("Selected {count} matching entries.")
        });
    }

    fn invert_selection(&mut self) {
        let show_hidden = self.show_hidden;
        let count = self.active_panel_mut().invert_visible_marks(show_hidden);
        self.notice = Some(if count == 0 {
            "No visible entries to invert.".to_owned()
        } else {
            format!("Inverted selection of {count} visible entries.")
        });
    }

    fn open_create_dialog(&mut self, kind: CreateKind) {
        let operation = match kind {
            CreateKind::Directory => "directory creation",
            CreateKind::File => "file creation",
        };
        if !self.allow_write(operation) {
            return;
        }
        self.create_dialog = Some(CreateDialog::new(kind));
        self.pending_create = None;
        self.notice = None;
    }

    fn cancel_create_dialog(&mut self) {
        self.create_dialog = None;
        self.pending_create = None;
        self.notice = None;
    }

    /// Applies one creation-dialog keystroke.
    ///
    /// Returns false when the dialog is not open, so the caller can fall back
    /// to the configured keymap.
    pub fn handle_create_input(&mut self, input: FilterInput) -> bool {
        if self.create_dialog.is_none() {
            return false;
        }

        match input {
            FilterInput::Char(character) => {
                if let Some(dialog) = self.create_dialog.as_mut() {
                    dialog.push(character);
                }
            }
            FilterInput::Backspace => {
                if let Some(dialog) = self.create_dialog.as_mut() {
                    dialog.backspace();
                }
            }
            FilterInput::Confirm => self.submit_create(),
            FilterInput::Cancel => self.cancel_create_dialog(),
        }

        true
    }

    fn submit_create(&mut self) {
        if self.pending_create.is_some() {
            return;
        }
        let operation = self
            .create_dialog
            .as_ref()
            .map_or("file creation", |dialog| match dialog.kind() {
                CreateKind::Directory => "directory creation",
                CreateKind::File => "file creation",
            });
        if !self.allow_write(operation) {
            return;
        }

        let Some(dialog) = self.create_dialog.as_ref() else {
            return;
        };
        if let Err(message) = dialog.validate_name() {
            if let Some(dialog) = self.create_dialog.as_mut() {
                dialog.set_error(message);
            }
            return;
        }
        let kind = dialog.kind();
        let name = OsString::from(dialog.input());
        let panel = self.active_panel;
        let Some(directory) = self.panels[panel.index()]
            .current_directory()
            .map(Path::to_path_buf)
        else {
            if let Some(dialog) = self.create_dialog.as_mut() {
                dialog.set_error("The panel has no directory to create in.");
            }
            return;
        };

        self.pending_create = Some(CreateRequest {
            panel,
            kind,
            directory,
            name,
        });
        self.notice = None;
    }

    /// Applies the backend result of a pending creation.
    ///
    /// A failure keeps the dialog open with the reason, so the user can correct
    /// the name; nothing is created. Success closes the dialog, reloads the
    /// panel and requests the cursor on the new entry.
    pub fn finish_create(&mut self, request: &CreateRequest, result: Result<PathBuf>) {
        self.pending_create = None;
        let target = request.target();
        let operation = match request.kind {
            CreateKind::Directory => OperationKind::CreateDirectory,
            CreateKind::File => OperationKind::CreateFile,
        };
        let error_detail = result.as_ref().err().map(ToString::to_string);
        log_operation(
            operation,
            result_status(&result),
            vec![target.clone()],
            error_detail.as_deref(),
        );

        match result {
            Ok(path) => {
                self.create_dialog = None;
                let panel = &mut self.panels[request.panel.index()];
                panel.request_focus(path);
                panel.request_reload();
                self.notice = Some(format!(
                    "Created {} {}.",
                    request.kind.noun(),
                    target.display()
                ));
            }
            Err(error) => {
                let message = create_error_message(request.kind, &target, &error);
                match self.create_dialog.as_mut() {
                    Some(dialog) => dialog.set_error(message),
                    None => self.notice = Some(message),
                }
            }
        }
    }

    fn open_rename_dialog(&mut self) {
        if !self.allow_write("renaming") {
            return;
        }
        let show_hidden = self.show_hidden;
        let entry = self.panels[self.active_panel.index()]
            .current_entry(show_hidden)
            .cloned();
        let Some(entry) = entry else {
            self.set_notice("There is no entry to rename.");
            return;
        };
        let original_name = self.panels[self.active_panel.index()]
            .visible_entries(show_hidden)
            .get(self.panels[self.active_panel.index()].cursor())
            .map(|entry| entry.name.clone())
            .unwrap_or_else(|| entry.name.clone());
        let source = entry.path;

        self.rename_dialog = Some(RenameDialog::new(source, original_name));
        self.pending_rename = None;
        self.rename_confirm = None;
        self.notice = None;
    }

    fn open_batch_rename_dialog(&mut self) {
        if !self.allow_write("batch renaming") {
            return;
        }
        let panel = self.active_panel;
        let show_hidden = self.show_hidden;
        let Some(directory) = self.panels[panel.index()]
            .current_directory()
            .map(Path::to_path_buf)
        else {
            self.set_notice("The active panel has no directory to batch rename in.");
            return;
        };

        let panel_view = &self.panels[panel.index()];
        let existing: Vec<OsString> = panel_view
            .entries()
            .iter()
            .filter_map(|entry| entry.path.file_name().map(OsStr::to_os_string))
            .collect();

        let mut candidates = Vec::new();
        if panel_view.marked_count() > 0 {
            for entry in panel_view.visible_entries(show_hidden) {
                if panel_view.is_marked(&entry.path) {
                    if let Some(name) = entry.path.file_name() {
                        candidates.push(Candidate::new(name.to_os_string(), entry.modified));
                    }
                }
            }
        } else if let Some(entry) = panel_view.current_entry(show_hidden) {
            if let Some(name) = entry.path.file_name() {
                candidates.push(Candidate::new(name.to_os_string(), entry.modified));
            }
        }

        if candidates.is_empty() {
            self.set_notice("There is no entry to batch rename.");
            return;
        }

        self.batch_rename_dialog = Some(BatchRenameDialog::new(directory, candidates, existing));
        self.pending_batch_rename = None;
        self.notice = None;
    }

    fn cancel_batch_rename_dialog(&mut self) {
        self.batch_rename_dialog = None;
        self.pending_batch_rename = None;
        self.notice = Some("Batch rename cancelled; nothing was changed.".to_owned());
    }

    /// Applies one batch rename dialog keystroke.
    ///
    /// Returns false when the dialog is not open, so the caller can fall back
    /// to the configured keymap. In list mode Enter validates the live preview
    /// and creates the exact plan request for the event loop; in a parameter
    /// or menu submode the same key confirms that submode.
    pub fn handle_batch_rename_input(&mut self, input: BatchRenameInput) -> bool {
        let Some(dialog) = self.batch_rename_dialog.as_ref() else {
            return false;
        };
        if self.pending_batch_rename.is_some() {
            return true;
        }
        let list_mode = dialog.is_list_mode();

        match input {
            BatchRenameInput::Cancel if list_mode => self.cancel_batch_rename_dialog(),
            BatchRenameInput::Confirm if list_mode => self.submit_batch_rename(),
            _ => {
                if let Some(dialog) = self.batch_rename_dialog.as_mut() {
                    dialog.handle_input(input);
                }
            }
        }

        true
    }

    fn submit_batch_rename(&mut self) {
        if !self.allow_write("batch renaming") {
            return;
        }
        let Some(dialog) = self.batch_rename_dialog.as_mut() else {
            return;
        };
        let plan = match dialog.confirm_plan() {
            Ok(plan) => plan,
            Err(_) => return,
        };
        let directory = dialog.directory().to_path_buf();
        self.pending_batch_rename = Some(BatchRenameRequest {
            panel: self.active_panel,
            directory,
            plan,
        });
        self.notice = None;
    }

    /// Applies the execution outcome of a pending batch rename.
    ///
    /// Success closes the dialog, stores the batch in the undo journal and
    /// reloads the panel. Failure closes the dialog as well, clears any stale
    /// undo record, reloads the panel and reports every entry's exact state.
    pub fn finish_batch_rename(&mut self, request: &BatchRenameRequest, outcome: ExecutionOutcome) {
        self.pending_batch_rename = None;
        self.batch_rename_dialog = None;
        self.panels[request.panel.index()].request_reload();
        let status = match &outcome {
            ExecutionOutcome::Completed { .. } => OperationStatus::Succeeded,
            ExecutionOutcome::Failed { .. } => OperationStatus::Failed,
        };
        log_operation(
            OperationKind::BatchRename,
            status,
            vec![request.directory.clone()],
            None,
        );

        match outcome {
            ExecutionOutcome::Completed { changes } => {
                let count = changes.len();
                let recorded = changes
                    .into_iter()
                    .map(|change| BatchRenameChange {
                        original: change.original,
                        target: change.target,
                    })
                    .collect();
                self.journal
                    .record_batch_rename(request.directory.clone(), recorded);
                self.batch_rename_panel = Some(request.panel);
                self.notice = Some(format!(
                    "Renamed {count} entries. Undo with the undo shortcut."
                ));
            }
            ExecutionOutcome::Failed {
                failure,
                recovery,
                items,
            } => {
                self.journal.clear();
                self.batch_rename_panel = None;
                self.notice = Some(format!(
                    "Batch rename failed: {}",
                    format_batch_failure(&failure, &recovery, &items)
                ));
            }
        }
    }

    fn start_undo(&mut self) {
        if !self.allow_write("undo") {
            return;
        }
        let Some(record) = self.journal.batch_rename() else {
            self.set_notice("Undo is not available.");
            return;
        };
        self.pending_undo = Some(BatchUndoRequest {
            panel: self.batch_rename_panel.unwrap_or(self.active_panel),
            directory: record.directory.clone(),
            changes: record.changes.clone(),
        });
        self.notice = None;
    }

    /// Applies the backend result of a pending undo.
    ///
    /// A successful undo clears the journal and reloads both panels. A refusal
    /// before any filesystem change (for example a collision with an unrelated
    /// entry) keeps the journal so the user can retry after removing the
    /// blocker. An execution failure reports the exact state and clears the
    /// journal because the directory is now partially changed.
    pub fn finish_undo(&mut self, request: &BatchUndoRequest, result: UndoOutcome) {
        self.pending_undo = None;
        let (status, detail) = match &result {
            Ok(ExecutionOutcome::Completed { .. }) => (OperationStatus::Succeeded, None),
            Ok(ExecutionOutcome::Failed { .. }) => (OperationStatus::Failed, None),
            Err(message) => (OperationStatus::Refused, Some(message.clone())),
        };
        log_operation(
            OperationKind::BatchUndo,
            status,
            vec![request.directory.clone()],
            detail.as_deref(),
        );
        match result {
            Ok(ExecutionOutcome::Completed { changes }) => {
                self.journal.clear();
                self.batch_rename_panel = None;
                self.refresh_panels();
                self.notice = Some(format!("Undid {} renames.", changes.len()));
            }
            Ok(ExecutionOutcome::Failed {
                failure,
                recovery,
                items,
            }) => {
                self.journal.clear();
                self.batch_rename_panel = None;
                self.refresh_panels();
                self.notice = Some(format!(
                    "Undo failed: {}",
                    format_batch_failure(&failure, &recovery, &items)
                ));
            }
            Err(message) => {
                self.set_notice(format!("Undo refused: {message}. Nothing was changed."));
            }
        }
    }

    fn open_copy_dialog(&mut self, action: Action) {
        if action == Action::Copy && !self.allow_write("copying") {
            return;
        }
        let show_hidden = self.show_hidden;
        let entry = self.panels[self.active_panel.index()]
            .current_entry(show_hidden)
            .cloned();
        let Some(entry) = entry else {
            self.set_notice("There is no entry to copy.");
            return;
        };
        let original_name = self.panels[self.active_panel.index()]
            .visible_entries(show_hidden)
            .get(self.panels[self.active_panel.index()].cursor())
            .map(|entry| entry.name.clone())
            .unwrap_or_else(|| entry.name.clone());
        let source = entry.path;

        self.copy_dialog = Some(CopyDialog::new(source.clone(), original_name.clone()));
        self.pending_copy = None;
        self.copy_confirm = None;
        self.notice = None;

        // Handle the specific copy action
        match action {
            Action::CopyName => {
                // Copy the original name to clipboard
                let _ = copy_to_clipboard(original_name.as_str());
                self.set_notice("Copied name to clipboard");
            }
            Action::CopyPath => {
                // Copy the path to clipboard
                if let Some(text) = source.to_str() {
                    let _ = copy_to_clipboard(text);
                    self.set_notice("Copied path to clipboard");
                }
            }
            Action::CopyMarked => {
                // Copy names of marked items to clipboard
                let marked_paths = self.panels[self.active_panel.index()].marked_paths();
                let names: String = marked_paths
                    .filter_map(|path| path.file_name().and_then(|f| f.to_str().map(String::from)))
                    .collect::<Vec<String>>()
                    .join(", ");
                if !names.is_empty() {
                    let _ = copy_to_clipboard(&names);
                    self.set_notice("Copied marked items names to clipboard");
                }
            }
            _ => {}
        }
    }

    fn start_move(&mut self) {
        if !self.allow_write("moving") {
            return;
        }
        let show_hidden = self.show_hidden;
        let source_panel = self.active_panel;
        let entry = self.panels[source_panel.index()]
            .current_entry(show_hidden)
            .cloned();
        let Some(entry) = entry else {
            self.set_notice("There is no entry to move.");
            return;
        };
        let destination_panel = source_panel.other();
        let Some(destination) = self.panels[destination_panel.index()]
            .current_directory()
            .map(Path::to_path_buf)
        else {
            self.set_notice("The other panel has no directory to move to.");
            return;
        };
        let Some(name) = entry.path.file_name().map(OsStr::to_os_string) else {
            self.set_notice("The selected entry has no name to move.");
            return;
        };
        let same_backend = self.panels_share_backend(source_panel, destination_panel);
        let target = destination.join(&name);
        if same_backend && target == entry.path {
            self.set_notice("Source and destination are the same; nothing was moved.");
            return;
        }
        if same_backend
            && entry.kind == EntryKind::Directory
            && (destination == entry.path || destination.starts_with(&entry.path))
        {
            self.set_notice("Cannot move a directory into itself.");
            return;
        }

        self.pending_move = Some(MoveRequest {
            source_panel,
            destination_panel,
            source: entry.path,
            destination,
            name,
            replace: false,
        });
        self.move_confirm = None;
        self.notice = None;
    }

    fn start_copy_to_other(&mut self) {
        if !self.allow_write("copying") {
            return;
        }
        let show_hidden = self.show_hidden;
        let source_panel = self.active_panel;
        let entry = self.panels[source_panel.index()]
            .current_entry(show_hidden)
            .cloned();
        let Some(entry) = entry else {
            self.set_notice("There is no entry to copy.");
            return;
        };
        let destination_panel = source_panel.other();
        let Some(destination) = self.panels[destination_panel.index()]
            .current_directory()
            .map(Path::to_path_buf)
        else {
            self.set_notice("The other panel has no directory to copy to.");
            return;
        };
        let Some(name) = entry.path.file_name().map(OsStr::to_os_string) else {
            self.set_notice("The selected entry has no name to copy.");
            return;
        };
        let same_backend = self.panels_share_backend(source_panel, destination_panel);
        let target = destination.join(&name);
        if same_backend && target == entry.path {
            self.set_notice("Source and destination are the same; nothing was copied.");
            return;
        }
        if same_backend
            && entry.kind == EntryKind::Directory
            && (destination == entry.path || destination.starts_with(&entry.path))
        {
            self.set_notice("Cannot copy a directory into itself.");
            return;
        }

        self.pending_copy_other = Some(MoveRequest {
            source_panel,
            destination_panel,
            source: entry.path,
            destination,
            name,
            replace: false,
        });
        self.notice = None;
    }

    fn start_delete(&mut self) {
        if !self.allow_write("deleting") {
            return;
        }
        let show_hidden = self.show_hidden;
        let targets: Vec<DeleteTarget> = {
            let panel = &self.panels[self.active_panel.index()];
            if panel.marked_count() > 0 {
                panel
                    .marked_paths()
                    .map(|path| {
                        let recursive = panel
                            .entries()
                            .iter()
                            .find(|entry| entry.path == path)
                            .is_some_and(|entry| entry.kind == EntryKind::Directory);
                        DeleteTarget::new(path.to_path_buf(), recursive)
                    })
                    .collect()
            } else {
                panel
                    .current_entry(show_hidden)
                    .map(|entry| {
                        DeleteTarget::new(entry.path.clone(), entry.kind == EntryKind::Directory)
                    })
                    .into_iter()
                    .collect()
            }
        };

        if targets.is_empty() {
            self.set_notice("There is no entry to delete.");
            return;
        }

        self.delete_dialog = Some(DeleteDialog::new(targets));
        self.pending_delete = None;
        self.notice = None;
    }

    fn cancel_delete_dialog(&mut self) {
        self.delete_dialog = None;
        self.pending_delete = None;
        self.notice = Some("Deletion cancelled; nothing was deleted.".to_owned());
    }

    fn open_link_dialog(&mut self, kind: LinkKind) {
        let operation = match kind {
            LinkKind::Symbolic => "symbolic link creation",
            LinkKind::Hard => "hard link creation",
        };
        if !self.allow_write(operation) {
            return;
        }
        let panel = self.active_panel;
        if self.panels[panel.index()].current_directory().is_none() {
            self.set_notice("The active panel has no directory to create a link in.");
            return;
        }

        match kind {
            LinkKind::Symbolic => {
                self.link_dialog = Some(LinkDialog::symbolic());
            }
            LinkKind::Hard => {
                let show_hidden = self.show_hidden;
                let entry = self.panels[panel.index()]
                    .current_entry(show_hidden)
                    .cloned();
                let Some(entry) = entry else {
                    self.set_notice("There is no entry to link.");
                    return;
                };
                self.link_dialog = Some(LinkDialog::hardlink(entry.path, entry.name));
            }
        }
        self.pending_link = None;
        self.link_confirm = None;
        self.notice = None;
    }

    fn cancel_link_dialog(&mut self) {
        self.link_dialog = None;
        self.pending_link = None;
        self.link_confirm = None;
        self.notice = None;
    }

    fn cancel_link_confirmation(&mut self) {
        self.link_confirm = None;
        if let Some(dialog) = self.link_dialog.as_mut() {
            dialog.set_error("Broken link creation cancelled; nothing was created.");
        }
        self.notice = None;
    }

    /// Applies one link-dialog keystroke (features 041 and 042).
    ///
    /// Returns false when the dialog is not open, so the caller can fall back
    /// to the configured keymap.
    pub fn handle_link_input(&mut self, input: LinkInput) -> bool {
        if self.link_dialog.is_none() {
            return false;
        }
        if self.pending_link.is_some() || self.link_confirm.is_some() {
            return true;
        }

        match input {
            LinkInput::Char(character) => {
                if let Some(dialog) = self.link_dialog.as_mut() {
                    dialog.push(character);
                }
            }
            LinkInput::Backspace => {
                if let Some(dialog) = self.link_dialog.as_mut() {
                    dialog.backspace();
                }
            }
            LinkInput::NextField => {
                if let Some(dialog) = self.link_dialog.as_mut() {
                    dialog.next_field();
                }
            }
            LinkInput::Confirm => self.submit_link(),
            LinkInput::Cancel => self.cancel_link_dialog(),
        }

        true
    }

    fn submit_link(&mut self) {
        if self.pending_link.is_some() {
            return;
        }
        let operation = match self.link_dialog.as_ref().map(LinkDialog::kind) {
            Some(LinkKind::Hard) => "hard link creation",
            Some(LinkKind::Symbolic) | None => "symbolic link creation",
        };
        if !self.allow_write(operation) {
            return;
        }
        let Some(dialog) = self.link_dialog.as_mut() else {
            return;
        };
        if let Err(message) = dialog.validate() {
            dialog.set_error(message.as_str());
            return;
        }
        let kind = dialog.kind();
        let name = OsString::from(dialog.name_input());
        let target = match kind {
            LinkKind::Symbolic => dialog.target_path(),
            LinkKind::Hard => match dialog.source() {
                Some(path) => path.to_path_buf(),
                None => {
                    dialog.set_error("There is no entry to link.");
                    return;
                }
            },
        };
        let panel = self.active_panel;
        let Some(directory) = self.panels[panel.index()]
            .current_directory()
            .map(Path::to_path_buf)
        else {
            if let Some(dialog) = self.link_dialog.as_mut() {
                dialog.set_error("The active panel has no directory to create a link in.");
            }
            return;
        };

        self.pending_link = Some(LinkRequest {
            panel,
            kind,
            target,
            directory,
            name,
            allow_dangling: false,
        });
        self.notice = None;
    }

    /// Applies the backend result of a pending link creation.
    ///
    /// A dangling symbolic link is never created before the user explicitly
    /// confirms its exact target and link path. Any other failure stays in the
    /// dialog with the exact path; success closes the dialog, reloads the
    /// panel and focuses the new link.
    pub fn finish_link(&mut self, request: &LinkRequest, result: Result<PathBuf>) {
        self.pending_link = None;
        let link_path = request.link_path();
        let error_detail = result.as_ref().err().map(ToString::to_string);
        log_operation(
            match request.kind {
                LinkKind::Symbolic => OperationKind::Symlink,
                LinkKind::Hard => OperationKind::Hardlink,
            },
            result_status(&result),
            vec![link_path.clone(), request.target.clone()],
            error_detail.as_deref(),
        );

        match result {
            Ok(path) => {
                self.link_dialog = None;
                self.link_confirm = None;
                let panel = &mut self.panels[request.panel.index()];
                panel.request_focus(path.clone());
                panel.request_reload();
                self.notice = Some(format!(
                    "Created {} {} -> {}.",
                    request.kind.noun(),
                    path.display(),
                    request.target.display()
                ));
            }
            Err(error) => {
                if request.kind == LinkKind::Symbolic
                    && !request.allow_dangling
                    && matches!(error, CoreError::DanglingSymlink { .. })
                {
                    let missing = match &error {
                        CoreError::DanglingSymlink { target } => target.clone(),
                        _ => link_path.clone(),
                    };
                    self.link_confirm = Some(LinkConfirmation {
                        dialog: ConfirmDialog::new(
                            "Create broken symbolic link?",
                            format!(
                                "Target {} does not exist. Create symbolic link {} pointing to it anyway?",
                                missing.display(),
                                link_path.display()
                            ),
                        ),
                        request: LinkRequest {
                            allow_dangling: true,
                            ..request.clone()
                        },
                    });
                    self.notice = None;
                } else {
                    let message = link_error_message(request.kind, &link_path, &error);
                    if let Some(dialog) = self.link_dialog.as_mut() {
                        dialog.set_error(&message);
                    } else {
                        self.notice = Some(message.clone());
                    }
                    if let Some(confirm) = self.link_confirm.as_mut() {
                        confirm.dialog.set_error(&message);
                    }
                }
            }
        }
    }

    fn open_permission_dialog(&mut self, kind: PermissionKind) {
        let operation = match kind {
            PermissionKind::Mode => "changing permissions",
            PermissionKind::Owner => "changing ownership",
        };
        if !self.allow_write(operation) {
            return;
        }
        let show_hidden = self.show_hidden;
        let entry = self.panels[self.active_panel.index()]
            .current_entry(show_hidden)
            .cloned();
        let Some(entry) = entry else {
            self.set_notice(format!("There is no entry to change {} for.", kind.noun()));
            return;
        };

        let dialog = match kind {
            PermissionKind::Mode => {
                PermissionDialog::chmod(entry.path, entry.name, entry.permissions)
            }
            PermissionKind::Owner => {
                PermissionDialog::chown(entry.path, entry.name, entry.uid, entry.gid)
            }
        };
        self.permission_dialog = Some(dialog);
        self.pending_permission = None;
        self.notice = None;
    }

    fn cancel_permission_dialog(&mut self) {
        self.permission_dialog = None;
        self.pending_permission = None;
        self.notice = None;
    }

    /// Applies one permission-dialog keystroke (features 043 and 044).
    ///
    /// Returns false when no permission dialog is open, so the caller can
    /// fall back to the configured keymap.
    pub fn handle_permission_input(&mut self, input: PermissionInput) -> bool {
        if self.permission_dialog.is_none() {
            return false;
        }
        if self.pending_permission.is_some() {
            return true;
        }

        match input {
            PermissionInput::Char(character) => {
                if let Some(dialog) = self.permission_dialog.as_mut() {
                    dialog.push(character);
                }
            }
            PermissionInput::Backspace => {
                if let Some(dialog) = self.permission_dialog.as_mut() {
                    dialog.backspace();
                }
            }
            PermissionInput::NextField => {
                if let Some(dialog) = self.permission_dialog.as_mut() {
                    dialog.next_field();
                }
            }
            PermissionInput::Confirm => self.submit_permission(),
            PermissionInput::Cancel => self.cancel_permission_dialog(),
        }

        true
    }

    fn submit_permission(&mut self) {
        if self.pending_permission.is_some() {
            return;
        }
        let operation = match self.permission_dialog.as_ref().map(PermissionDialog::kind) {
            Some(PermissionKind::Owner) => "changing ownership",
            Some(PermissionKind::Mode) | None => "changing permissions",
        };
        if !self.allow_write(operation) {
            return;
        }
        let Some(dialog) = self.permission_dialog.as_mut() else {
            return;
        };

        let change = match dialog.kind() {
            PermissionKind::Mode => match dialog.parse_mode() {
                Ok(mode) => PermissionChange::Mode(mode),
                Err(message) => {
                    dialog.set_error(message);
                    return;
                }
            },
            PermissionKind::Owner => match dialog.parse_owner() {
                Ok((uid, gid)) => PermissionChange::Owner { uid, gid },
                Err(message) => {
                    dialog.set_error(message);
                    return;
                }
            },
        };
        let target = dialog.target().to_path_buf();
        self.pending_permission = Some(PermissionRequest {
            panel: self.active_panel,
            target,
            change,
        });
        self.notice = None;
    }

    /// Applies the backend result of a pending permission or ownership change.
    ///
    /// A failure keeps the dialog open with the exact path and reason. Success
    /// closes the dialog, reloads the panel, keeps focus on the modified entry
    /// and reports the resulting permissions or ids.
    pub fn finish_permission(&mut self, request: &PermissionRequest, result: Result<()>) {
        self.pending_permission = None;
        let target = request.target.clone();
        let error_detail = result.as_ref().err().map(ToString::to_string);
        log_operation(
            match request.change {
                PermissionChange::Mode(_) => OperationKind::Chmod,
                PermissionChange::Owner { .. } => OperationKind::Chown,
            },
            result_status(&result),
            vec![target.clone()],
            error_detail.as_deref(),
        );

        match result {
            Ok(()) => {
                self.permission_dialog = None;
                let panel = &mut self.panels[request.panel.index()];
                panel.request_focus(target.clone());
                panel.request_reload();
                let notice = match request.change {
                    PermissionChange::Mode(mode) => format!(
                        "Changed permissions of {} to {}.",
                        target.display(),
                        mode_label(mode)
                    ),
                    PermissionChange::Owner { uid, gid } => {
                        format!("Changed owner of {} to {uid}:{gid}.", target.display())
                    }
                };
                self.notice = Some(notice);
            }
            Err(error) => {
                let message = permission_error_message(request.kind(), &target, &error);
                if let Some(dialog) = self.permission_dialog.as_mut() {
                    dialog.set_error(&message);
                } else {
                    self.notice = Some(message);
                }
            }
        }
    }

    fn cancel_rename_dialog(&mut self) {
        self.rename_dialog = None;
        self.pending_rename = None;
        self.rename_confirm = None;
        self.notice = None;
    }

    fn cancel_copy_dialog(&mut self) {
        self.copy_dialog = None;
        self.pending_copy = None;
        self.copy_confirm = None;
        self.notice = None;
    }

    fn cancel_rename_confirmation(&mut self) {
        self.rename_confirm = None;
        if let Some(dialog) = self.rename_dialog.as_mut() {
            dialog.set_error("Replacement cancelled; nothing was changed.");
        }
        self.notice = None;
    }

    fn cancel_copy_confirmation(&mut self) {
        self.copy_confirm = None;
        if let Some(dialog) = self.copy_dialog.as_mut() {
            dialog.set_error("Replacement cancelled; nothing was changed.");
        }
        self.notice = None;
    }

    fn cancel_move_confirmation(&mut self) {
        self.move_confirm = None;
        self.notice = Some("Move cancelled; nothing was changed.".to_owned());
    }

    /// Applies one rename-dialog keystroke.
    ///
    /// Returns false when the dialog is not open, so the caller can fall back
    /// to the configured keymap.
    pub fn handle_rename_input(&mut self, input: FilterInput) -> bool {
        if self.rename_dialog.is_none() {
            return false;
        }
        if self.rename_confirm.is_some() {
            return true;
        }

        match input {
            FilterInput::Char(character) => {
                if let Some(dialog) = self.rename_dialog.as_mut() {
                    dialog.push(character);
                }
            }
            FilterInput::Backspace => {
                if let Some(dialog) = self.rename_dialog.as_mut() {
                    dialog.backspace();
                }
            }
            FilterInput::Confirm => self.submit_rename(),
            FilterInput::Cancel => self.cancel_rename_dialog(),
        }

        true
    }

    /// Applies one copy-dialog keystroke.
    ///
    /// Returns false when the dialog is not open, so the caller can fall back
    /// to the configured keymap.
    pub fn handle_copy_input(&mut self, input: FilterInput) -> bool {
        if self.copy_dialog.is_none() {
            return false;
        }
        if self.copy_confirm.is_some() {
            return true;
        }

        match input {
            FilterInput::Char(character) => {
                if let Some(dialog) = self.copy_dialog.as_mut() {
                    dialog.push(character);
                }
            }
            FilterInput::Backspace => {
                if let Some(dialog) = self.copy_dialog.as_mut() {
                    dialog.backspace();
                }
            }
            FilterInput::Confirm => self.submit_copy(),
            FilterInput::Cancel => self.cancel_copy_dialog(),
        }

        true
    }

    /// Applies one permanent-deletion confirmation keystroke.
    ///
    /// Returns false when no deletion confirmation is open, so the caller can
    /// fall back to the configured keymap. Enter submits the exact pending
    /// targets to the event loop; Esc or Cancel closes the dialog without
    /// deleting anything.
    pub fn handle_delete_input(&mut self, input: FilterInput) -> bool {
        if self.delete_dialog.is_none() {
            return false;
        }
        if self.pending_delete.is_some() {
            return true;
        }

        match input {
            FilterInput::Confirm => self.submit_delete(),
            FilterInput::Cancel => self.cancel_delete_dialog(),
            FilterInput::Char(_) | FilterInput::Backspace => {}
        }

        true
    }

    /// Applies one keystroke while a replacement confirmation is open.
    ///
    /// Returns false when no confirmation is open. Enter runs the pending
    /// operation with explicit replacement; Esc cancels it without touching
    /// the filesystem.
    pub fn handle_confirm_input(&mut self, input: FilterInput) -> bool {
        if !self.confirm_open() {
            return false;
        }

        match input {
            FilterInput::Confirm => {
                if self.read_only {
                    let had_pending = self.rename_confirm.take().is_some()
                        | self.copy_confirm.take().is_some()
                        | self.move_confirm.take().is_some()
                        | self.link_confirm.take().is_some()
                        | self.run_confirm.take().is_some()
                        | self.privilege_confirm.take().is_some();
                    if had_pending {
                        self.set_notice("Read-only mode: the confirmed write is disabled.");
                    }
                    return true;
                }
                if let Some(confirm) = self.rename_confirm.take() {
                    self.pending_rename = Some(confirm.request);
                } else if let Some(confirm) = self.copy_confirm.take() {
                    self.pending_copy = Some(confirm.request);
                } else if let Some(confirm) = self.move_confirm.take() {
                    self.pending_move = Some(confirm.request);
                } else if let Some(confirm) = self.link_confirm.take() {
                    self.pending_link = Some(confirm.request);
                } else if let Some(confirm) = self.run_confirm.take() {
                    self.pending_open = Some(OpenRequest {
                        kind: OpenKind::Run,
                        path: confirm.path,
                        custom_action: None,
                    });
                } else if let Some(confirm) = self.privilege_confirm.take() {
                    self.pending_privileged_permission = Some(confirm.request);
                }
                self.notice = None;
            }
            FilterInput::Cancel => {
                if self.rename_confirm.is_some() {
                    self.cancel_rename_confirmation();
                } else if self.copy_confirm.is_some() {
                    self.cancel_copy_confirmation();
                } else if self.move_confirm.is_some() {
                    self.cancel_move_confirmation();
                } else if self.link_confirm.is_some() {
                    self.cancel_link_confirmation();
                } else if self.run_confirm.take().is_some() {
                    self.set_notice("Execution cancelled; nothing was run.");
                } else if self.privilege_confirm.take().is_some() {
                    self.set_notice("Sudo request cancelled; nothing was changed.");
                }
            }
            FilterInput::Char(_) | FilterInput::Backspace => {}
        }

        true
    }

    fn submit_delete(&mut self) {
        if self.pending_delete.is_some() {
            return;
        }
        if !self.allow_write("deleting") {
            return;
        }
        let Some(dialog) = self.delete_dialog.as_ref() else {
            return;
        };
        if dialog.is_empty() {
            self.cancel_delete_dialog();
            return;
        }
        self.pending_delete = Some(DeleteRequest {
            panel: self.active_panel,
            targets: dialog.targets().to_vec(),
        });
        self.notice = None;
    }

    fn submit_rename(&mut self) {
        if self.pending_rename.is_some() {
            return;
        }
        if !self.allow_write("renaming") {
            return;
        }
        let Some(dialog) = self.rename_dialog.as_mut() else {
            return;
        };
        if let Err(message) = dialog.validate_name() {
            dialog.set_error(message.as_str());
            return;
        }
        let new_name = OsString::from(dialog.input());
        let source = dialog.source().to_path_buf();
        let panel = self.active_panel;
        if self.panels[panel.index()].current_directory().is_none() {
            dialog.set_error("The panel has no directory to rename in.");
            return;
        }

        self.pending_rename = Some(RenameRequest {
            panel,
            source,
            new_name,
            replace: false,
        });
        self.notice = None;
    }

    fn submit_copy(&mut self) {
        if self.pending_copy.is_some() {
            return;
        }
        if !self.allow_write("copying") {
            return;
        }
        let Some(dialog) = self.copy_dialog.as_mut() else {
            return;
        };
        if let Err(message) = dialog.validate_name() {
            dialog.set_error(message.as_str());
            return;
        }
        let new_name = OsString::from(dialog.input());
        let source = dialog.source().to_path_buf();
        let panel = self.active_panel;
        if self.panels[panel.index()].current_directory().is_none() {
            dialog.set_error("The panel has no directory to copy in.");
            return;
        }

        self.pending_copy = Some(CopyRequest {
            panel,
            source,
            new_name,
            replace: false,
        });
        self.notice = None;
    }

    /// Applies the backend result of a pending rename.
    ///
    /// A collision without explicit replacement opens a confirmation with the
    /// exact target path. Success closes the dialog, reloads the panel and
    /// focuses the renamed entry.
    pub fn finish_rename(&mut self, request: &RenameRequest, result: Result<PathBuf>) {
        self.pending_rename = None;
        let target = request.target();
        let error_detail = result.as_ref().err().map(ToString::to_string);
        log_operation(
            OperationKind::Rename,
            result_status(&result),
            vec![request.source.clone(), target.clone()],
            error_detail.as_deref(),
        );

        match result {
            Ok(path) => {
                self.rename_dialog = None;
                self.rename_confirm = None;
                let panel = &mut self.panels[request.panel.index()];
                panel.request_focus(path.clone());
                panel.request_reload();
                self.notice = Some(format!("Renamed to {}.", path.display()));
            }
            Err(error) => {
                if is_target_exists_error(&error) && !request.replace {
                    self.rename_confirm = Some(RenameConfirmation {
                        dialog: replacement_confirmation(
                            &target,
                            &format!("replace it with {}", request.source.display()),
                        ),
                        request: RenameRequest {
                            replace: true,
                            ..request.clone()
                        },
                    });
                    self.notice = None;
                } else {
                    let message = rename_error_message(&target, &error);
                    if let Some(dialog) = self.rename_dialog.as_mut() {
                        dialog.set_error(&message);
                    } else {
                        self.notice = Some(message.clone());
                    }
                    if let Some(confirm) = self.rename_confirm.as_mut() {
                        confirm.dialog.set_error(&message);
                    }
                }
            }
        }
    }

    /// Applies the backend result of a pending copy.
    ///
    /// A collision without explicit replacement opens a confirmation with the
    /// exact target path. Success closes the dialog, reloads the panel and
    /// focuses the copied entry.
    pub fn finish_copy(&mut self, request: &CopyRequest, result: Result<PathBuf>) {
        self.pending_copy = None;
        let target = request.target();
        let error_detail = result.as_ref().err().map(ToString::to_string);
        log_operation(
            OperationKind::Copy,
            result_status(&result),
            vec![request.source.clone(), target.clone()],
            error_detail.as_deref(),
        );

        match result {
            Ok(path) => {
                self.copy_dialog = None;
                self.copy_confirm = None;
                let panel = &mut self.panels[request.panel.index()];
                panel.request_focus(path.clone());
                panel.request_reload();
                self.notice = Some(format!("Copied to {}.", path.display()));
            }
            Err(error) => {
                if is_target_exists_error(&error) && !request.replace {
                    self.copy_confirm = Some(CopyConfirmation {
                        dialog: replacement_confirmation(
                            &target,
                            &format!("replace it with a copy of {}", request.source.display()),
                        ),
                        request: CopyRequest {
                            replace: true,
                            ..request.clone()
                        },
                    });
                    self.notice = None;
                } else {
                    let message = copy_error_message(&target, &error);
                    if let Some(dialog) = self.copy_dialog.as_mut() {
                        dialog.set_error(&message);
                    } else {
                        self.notice = Some(message.clone());
                    }
                    if let Some(confirm) = self.copy_confirm.as_mut() {
                        confirm.dialog.set_error(&message);
                    }
                }
            }
        }
    }

    /// Applies the backend result of a pending move.
    ///
    /// A collision without explicit replacement opens a confirmation with the
    /// exact target path. Success reloads both panels so the old panel drops
    /// the entry and the destination panel shows it, focusing the moved entry
    /// in the destination panel.
    pub fn finish_move(&mut self, request: &MoveRequest, result: Result<PathBuf>) {
        self.pending_move = None;
        let target = request.target();
        let error_detail = result.as_ref().err().map(ToString::to_string);
        log_operation(
            OperationKind::Move,
            result_status(&result),
            vec![request.source.clone(), target.clone()],
            error_detail.as_deref(),
        );

        match result {
            Ok(path) => {
                self.move_confirm = None;
                let source_panel = &mut self.panels[request.source_panel.index()];
                source_panel.request_reload();
                let destination_panel = &mut self.panels[request.destination_panel.index()];
                destination_panel.request_focus(path.clone());
                destination_panel.request_reload();
                self.notice = Some(format!("Moved to {}.", path.display()));
            }
            Err(error) => {
                if is_target_exists_error(&error) && !request.replace {
                    self.move_confirm = Some(MoveConfirmation {
                        dialog: replacement_confirmation(
                            &target,
                            &format!("move {} over it", request.source.display()),
                        ),
                        request: MoveRequest {
                            replace: true,
                            ..request.clone()
                        },
                    });
                    self.notice = None;
                } else {
                    let message = move_error_message(&target, &error);
                    if let Some(confirm) = self.move_confirm.as_mut() {
                        confirm.dialog.set_error(&message);
                    } else {
                        self.notice = Some(message);
                    }
                }
            }
        }
    }

    /// Applies the backend result of a pending permanent deletion.
    ///
    /// The confirmation closes in both cases and the panel reloads so a
    /// partial failure shows exactly what remains. Success reports the count
    /// (and the exact path for a single item); failure keeps the backend
    /// error with its path and states that remaining entries were not
    /// deleted. No trash or Undo step exists.
    pub fn finish_delete(&mut self, request: &DeleteRequest, result: Result<usize>) {
        self.pending_delete = None;
        self.delete_dialog = None;
        self.panels[request.panel.index()].request_reload();
        let error_detail = result.as_ref().err().map(ToString::to_string);
        log_operation(
            OperationKind::Delete,
            result_status(&result),
            request
                .targets
                .iter()
                .map(|target| target.path.clone())
                .collect(),
            error_detail.as_deref(),
        );

        match result {
            Ok(count) => {
                self.journal.clear();
                self.batch_rename_panel = None;
                let notice = match request.targets.as_slice() {
                    [only] => format!("Permanently deleted {}.", only.path.display()),
                    _ => format!("Permanently deleted {count} items."),
                };
                self.notice = Some(notice);
            }
            Err(error) => {
                self.notice = Some(format!(
                    "Deletion stopped: {error}. Remaining entries were not deleted."
                ));
            }
        }
    }

    /// Starts typing into the quick filter of the active panel.
    pub fn start_filter(&mut self) {
        if self.favorites_open
            || self.connections_open
            || self.info_open
            || self.palette.is_some()
            || self.config_dialog.is_some()
            || self.selection_dialog.is_some()
            || self.create_dialog.is_some()
            || self.delete_dialog.is_some()
            || self.rename_dialog.is_some()
            || self.batch_rename_dialog.is_some()
            || self.copy_dialog.is_some()
            || self.link_dialog.is_some()
            || self.permission_dialog.is_some()
            || self.search_dialog.is_some()
            || self.sync_dialog.is_some()
            || self.confirm_open()
        {
            return;
        }
        self.filter_editing = true;
        self.notice = None;
    }

    /// Opens the integrated command line on a local active panel.
    fn start_command_line(&mut self, with_selection: bool) {
        if self.active_panel_is_remote() {
            self.set_notice("Command line is only available on local panels.");
            return;
        }
        if with_selection && self.command_selection_paths().is_empty() {
            self.set_notice("There is no current or marked entry to pass to the command.");
            return;
        }
        self.command_line = Some(CommandLine::new());
        self.command_line_with_selection = with_selection;
        self.notice = None;
    }

    fn cancel_command_line(&mut self) {
        self.command_line = None;
        self.command_line_with_selection = false;
        self.notice = None;
    }

    /// Returns marked paths, falling back to the current entry when nothing
    /// is marked. Paths stay lossless for non-UTF-8 names.
    fn command_selection_paths(&self) -> Vec<PathBuf> {
        let panel = self.panel(self.active_panel);
        let marked: Vec<PathBuf> = panel
            .entries()
            .iter()
            .filter(|entry| panel.is_marked(&entry.path))
            .map(|entry| entry.path.clone())
            .collect();
        if !marked.is_empty() {
            return marked;
        }
        panel
            .current_entry(self.show_hidden)
            .map(|entry| vec![entry.path.clone()])
            .unwrap_or_default()
    }

    /// Queues an interactive shell or terminal in the active local directory
    /// (features 169–173). Read-only mode refuses the action with the
    /// external-shell warning; remote panels never start local shells.
    fn start_shell(&mut self, kind: ShellKind) {
        if self.read_only {
            OperationLogEntry::new(
                OperationKind::Shell,
                OperationStatus::Refused,
                Vec::new(),
                Some("read-only mode"),
            )
            .emit();
            self.set_notice(format!(
                "Read-only mode: {} is disabled. {READ_ONLY_WARNING}",
                kind.action_description()
            ));
            return;
        }
        if self.active_panel_is_remote() {
            self.set_notice(format!(
                "{} is only available on local panels.",
                kind.title()
            ));
            return;
        }
        let Some(directory) = self
            .panel(self.active_panel)
            .current_directory()
            .map(Path::to_path_buf)
        else {
            self.set_notice(format!(
                "The active panel has no directory for {}.",
                kind.label()
            ));
            return;
        };
        self.pending_shell = Some(ShellRequest {
            kind,
            working_directory: directory,
        });
        self.notice = None;
    }

    /// Applies one command-line keystroke (features 165–168).
    ///
    /// Returns false when the command line is not being edited, so the caller
    /// can fall back to the configured keymap.
    pub fn handle_command_line_input(&mut self, input: CommandLineInput) -> bool {
        if self.command_line.is_none() {
            return false;
        }

        match input {
            CommandLineInput::Char(character) => {
                if let Some(line) = self.command_line.as_mut() {
                    line.insert_char(character);
                }
                self.notice = None;
            }
            CommandLineInput::Backspace => {
                if let Some(line) = self.command_line.as_mut() {
                    line.backspace();
                }
                self.notice = None;
            }
            CommandLineInput::Delete => {
                if let Some(line) = self.command_line.as_mut() {
                    line.delete();
                }
                self.notice = None;
            }
            CommandLineInput::Left => {
                if let Some(line) = self.command_line.as_mut() {
                    line.move_left();
                }
            }
            CommandLineInput::Right => {
                if let Some(line) = self.command_line.as_mut() {
                    line.move_right();
                }
            }
            CommandLineInput::Home => {
                if let Some(line) = self.command_line.as_mut() {
                    line.move_home();
                }
            }
            CommandLineInput::End => {
                if let Some(line) = self.command_line.as_mut() {
                    line.move_end();
                }
            }
            CommandLineInput::HistoryPrevious => {
                let history = &self.command_history;
                if let Some(line) = self.command_line.as_mut() {
                    line.history_previous(history);
                }
                self.notice = None;
            }
            CommandLineInput::HistoryNext => {
                let history = &self.command_history;
                if let Some(line) = self.command_line.as_mut() {
                    line.history_next(history);
                }
                self.notice = None;
            }
            CommandLineInput::Complete => {
                let Some(directory) = self
                    .panel(self.active_panel)
                    .current_directory()
                    .map(Path::to_path_buf)
                else {
                    self.set_notice("The active panel has no directory for completion.");
                    return true;
                };
                let outcome = self
                    .command_line
                    .as_mut()
                    .map(|line| line.complete_path(&directory));
                match outcome {
                    Some(CompletionOutcome::Completed) => self.notice = None,
                    Some(CompletionOutcome::NoMatch) => self.set_notice("No path completion."),
                    Some(CompletionOutcome::Ambiguous) => {
                        self.set_notice(
                            "Multiple path completions; press Tab after more characters.",
                        );
                    }
                    None => {}
                }
            }
            CommandLineInput::Confirm => self.submit_command_line(),
            CommandLineInput::Cancel => self.cancel_command_line(),
        }
        true
    }

    /// Parses, validates and queues the current command line.
    fn submit_command_line(&mut self) {
        let Some(line) = self.command_line.as_ref() else {
            return;
        };
        let input = line.bytes().to_vec();
        let parsed = match parse_command(&input) {
            Ok(parsed) => parsed,
            Err(error) => {
                self.set_notice(format!("Invalid command: {error}"));
                return;
            }
        };
        let mut kind = match parsed {
            ParsedCommand::Program { program, arguments } => {
                CommandRequestKind::Program { program, arguments }
            }
            ParsedCommand::Shell { script } => CommandRequestKind::Shell { script },
        };
        if self.command_line_with_selection {
            let paths = self.command_selection_paths();
            if paths.is_empty() {
                self.command_line = None;
                self.command_line_with_selection = false;
                self.set_notice("There is no current or marked entry to pass to the command.");
                return;
            }
            match &mut kind {
                CommandRequestKind::Program { arguments, .. } => {
                    arguments.extend(paths.into_iter().map(PathBuf::into_os_string));
                }
                CommandRequestKind::Shell { .. } => {
                    self.set_notice(
                        "Commands with a selection must use program arguments; leading ! is not supported.",
                    );
                    return;
                }
            }
        }
        let operation = match &kind {
            CommandRequestKind::Program { .. } => OperationKind::CommandLine,
            CommandRequestKind::Shell { .. } => OperationKind::Shell,
        };

        if self.read_only {
            OperationLogEntry::new(
                operation,
                OperationStatus::Refused,
                Vec::new(),
                Some("read-only mode"),
            )
            .emit();
            self.command_line = None;
            self.command_line_with_selection = false;
            self.set_notice(format!(
                "Read-only mode: commands are disabled. {READ_ONLY_WARNING}"
            ));
            return;
        }

        if self.active_panel_is_remote() {
            self.command_line = None;
            self.command_line_with_selection = false;
            self.set_notice("Command line is only available on local panels.");
            return;
        }

        let working_directory = self
            .panel(self.active_panel)
            .current_directory()
            .map(Path::to_path_buf);
        self.command_history.record(&input);
        self.command_line = None;
        self.command_line_with_selection = false;
        self.notice = None;
        self.pending_command = Some(CommandRequest {
            kind,
            working_directory,
        });
    }

    /// Applies one quick-filter keystroke.
    ///
    /// Returns false when the filter is not being edited, so the caller can
    /// fall back to the configured keymap.
    pub fn handle_filter_input(&mut self, input: FilterInput) -> bool {
        if !self.filter_editing {
            return false;
        }

        let show_hidden = self.show_hidden;

        match input {
            FilterInput::Char(character) => {
                let mut filter = self.panel(self.active_panel).filter().to_owned();
                filter.push(character);
                self.active_panel_mut().set_filter(filter, show_hidden);
            }
            FilterInput::Backspace => {
                let mut filter = self.panel(self.active_panel).filter().to_owned();
                filter.pop();
                self.active_panel_mut().set_filter(filter, show_hidden);
            }
            FilterInput::Confirm => self.filter_editing = false,
            FilterInput::Cancel => {
                self.filter_editing = false;
                self.active_panel_mut().clear_filter(show_hidden);
            }
        }

        true
    }

    /// Applies one command-palette keystroke.
    ///
    /// Returns false when the palette is not open, so the caller can fall back
    /// to the configured keymap.
    pub fn handle_palette_input(&mut self, input: PaletteInput) -> bool {
        let Some(palette) = self.palette.as_mut() else {
            return false;
        };

        match input {
            PaletteInput::Char(character) => palette.push_char(character),
            PaletteInput::Backspace => palette.pop_char(),
            PaletteInput::Up => palette.move_up(),
            PaletteInput::Down => palette.move_down(),
            PaletteInput::Home => palette.move_home(),
            PaletteInput::End => palette.move_end(),
            PaletteInput::Confirm => {
                let command = palette.selected().map(|item| item.command.clone());
                if let Some(command) = command {
                    self.palette = None;
                    self.notice = None;
                    self.execute_command(command);
                }
            }
            PaletteInput::Cancel => {
                self.palette = None;
                self.notice = None;
            }
        }

        true
    }

    /// Applies a pointer event from the terminal.
    ///
    /// A left click activates the panel and selects the clicked entry. A right
    /// click opens the context menu for the panel/entry under the pointer.
    /// The wheel scrolls the panel under the pointer without changing which
    /// panel is active. Modal overlays ignore pointer events.
    pub fn handle_pointer(&mut self, pointer: PointerEvent, viewport: Rect) {
        if self.command_line.is_some()
            || self.palette.is_some()
            || self.favorites_open
            || self.connections_open
            || self.info_open
            || self.search_dialog.is_some()
            || self.sync_dialog.is_some()
            || self.virtual_panel.is_some()
            || self.archive_panel.is_some()
            || self.config_dialog.is_some()
            || self.selection_dialog.is_some()
            || self.create_dialog.is_some()
            || self.delete_dialog.is_some()
            || self.rename_dialog.is_some()
            || self.batch_rename_dialog.is_some()
            || self.copy_dialog.is_some()
            || self.link_dialog.is_some()
            || self.permission_dialog.is_some()
            || self.confirm_open()
        {
            return;
        }

        if pointer.kind == PointerKind::ContextMenu {
            self.open_context_menu(pointer, viewport);
            return;
        }

        self.context_menu = None;

        let (panels, _) = geometry::split(viewport);
        let Some((id, area)) = geometry::panel_at(panels, pointer.column, pointer.row) else {
            return;
        };
        let show_hidden = self.show_hidden;

        match pointer.kind {
            PointerKind::Click => {
                self.set_active_panel(id);
                let scroll = self.panel(id).scroll();
                let inner = geometry::inner(area);

                if let Some(index) = geometry::entry_index(inner, scroll, pointer.row) {
                    if index < self.panel(id).visible_len(show_hidden) {
                        self.panel_mut(id).set_cursor(index, show_hidden);
                    }
                }

                self.notice = None;
            }
            PointerKind::ScrollUp => {
                self.panel_mut(id).move_cursor(Motion::Up, show_hidden);
            }
            PointerKind::ScrollDown => {
                self.panel_mut(id).move_cursor(Motion::Down, show_hidden);
            }
            // Right clicks are handled above before this match.
            PointerKind::ContextMenu => {}
        }
    }

    fn active_panel_mut(&mut self) -> &mut Panel {
        &mut self.panels[self.active_panel.index()]
    }

    fn move_active(&mut self, motion: Motion) {
        let show_hidden = self.show_hidden;
        self.active_panel_mut().move_cursor(motion, show_hidden);
        self.notice = None;
    }

    fn toggle_hidden(&mut self) {
        self.show_hidden = !self.show_hidden;
        self.config.general.show_hidden = self.show_hidden;
        for panel in &mut self.panels {
            panel.reconcile(self.show_hidden);
        }
        self.notice = None;
    }

    fn cycle_sort(&mut self) {
        let show_hidden = self.show_hidden;
        let next = self.active_panel_mut().sort_key().next();
        self.active_panel_mut().set_sort_key(next, show_hidden);
        self.notice = None;
    }

    fn history_back(&mut self) {
        if self.active_panel_mut().history_back().is_some() {
            self.notice = None;
        } else {
            self.set_notice("No older directory in history.");
        }
    }

    fn history_forward(&mut self) {
        if self.active_panel_mut().history_forward().is_some() {
            self.notice = None;
        } else {
            self.set_notice("No newer directory in history.");
        }
    }

    fn open_connections(&mut self) {
        if self.config.connections.profiles.is_empty() {
            self.set_notice("No connection profiles configured.");
            return;
        }
        self.connections_cursor = 0;
        self.connections_open = true;
        self.notice = None;
    }

    fn handle_connections_action(&mut self, action: Action) {
        let count = self.config.connections.profiles.len();
        match action {
            Action::MoveUp => {
                self.connections_cursor = self.connections_cursor.saturating_sub(1);
            }
            Action::MoveDown => {
                if self.connections_cursor.saturating_add(1) < count {
                    self.connections_cursor += 1;
                }
            }
            Action::MoveHome => self.connections_cursor = 0,
            Action::MoveEnd => {
                self.connections_cursor = count.saturating_sub(1);
            }
            Action::Open => self.select_connection_profile(),
            Action::Cancel => {
                self.connections_open = false;
                self.notice = None;
            }
            _ => {}
        }
    }

    fn select_connection_profile(&mut self) {
        let Some(profile) = self
            .config
            .connections
            .profiles
            .get(self.connections_cursor)
            .cloned()
        else {
            self.connections_open = false;
            self.set_notice("No connection profile selected.");
            return;
        };
        self.connections_open = false;
        self.pending_connection = Some(ConnectionRequest {
            panel: self.active_panel,
            profile,
        });
        self.notice = None;
    }

    fn open_favorites(&mut self) {
        if self.favorites.is_empty() {
            self.set_notice("No favorite directories configured.");
            return;
        }
        self.favorites_cursor = 0;
        self.favorites_open = true;
        self.notice = None;
    }

    fn handle_favorites_action(&mut self, action: Action) {
        match action {
            Action::MoveUp => {
                self.favorites_cursor = self.favorites_cursor.saturating_sub(1);
            }
            Action::MoveDown => {
                if self.favorites_cursor.saturating_add(1) < self.favorites.len() {
                    self.favorites_cursor += 1;
                }
            }
            Action::MoveHome => self.favorites_cursor = 0,
            Action::MoveEnd => {
                self.favorites_cursor = self.favorites.len().saturating_sub(1);
            }
            Action::Open => self.open_selected_favorite(),
            Action::Cancel => {
                self.favorites_open = false;
                self.notice = None;
            }
            _ => {}
        }
    }

    /// Opens the plain-text or metadata preview in the other panel.
    ///
    /// The preview reads at most the bounded `PreviewOptions` limits and never
    /// starts an image, PDF or binary viewer.
    fn open_quick_preview(&mut self) {
        if self.active_panel_is_remote() {
            self.set_notice("Quick preview is only available on local panels.");
            return;
        }
        let Some(entry) = self.panels[self.active_panel.index()]
            .current_entry(self.show_hidden)
            .cloned()
        else {
            self.set_notice("There is no entry to preview.");
            return;
        };

        let path = entry.path;
        let preview = rcommander_search::preview_path(&path, &PreviewOptions::default())
            .map_err(|error| format!("Cannot preview {}: {error}", path.display()));
        self.quick_preview = Some(QuickPreview {
            source_panel: self.active_panel,
            target_panel: self.active_panel.other(),
            path,
            preview,
        });
        self.notice = None;
    }

    /// Closes the quick preview without quitting the application.
    fn close_quick_preview(&mut self) {
        self.quick_preview = None;
        self.notice = None;
    }

    /// Updates every listed directory entry with a computed total size.
    ///
    /// The result is remembered so a later relisting of the same directory
    /// keeps the measured value instead of reverting to raw directory
    /// metadata. Returns true when an entry was updated immediately.
    pub fn apply_directory_size(&mut self, path: &Path, size: u64) -> bool {
        self.directory_sizes.insert(path.to_path_buf(), size);
        let mut updated = false;
        for panel in &mut self.panels {
            updated |= panel.set_directory_size(path, size);
        }
        updated
    }

    /// True when a background worker already reported the directory size.
    #[must_use]
    pub fn has_directory_size(&self, path: &Path) -> bool {
        self.directory_sizes.contains_key(path)
    }

    fn open_search_dialog(&mut self) {
        if self.active_panel_is_remote() {
            self.set_notice("Search is only available on local panels.");
            return;
        }
        self.search_dialog = Some(SearchDialog::new());
        self.context_menu = None;
        self.notice = None;
    }

    /// Starts a read-only one-way comparison of the two panel directories.
    ///
    /// The active panel is the source and the other panel is the target, so
    /// switching panels chooses the direction. Bidirectional synchronization
    /// (feature 191) is not offered. Planning runs on a background worker and
    /// the resulting exact plan is shown for explicit confirmation before any
    /// write. Read-only mode refuses starting a write operation.
    fn start_sync_plan(&mut self) {
        if self.sync_in_progress {
            self.set_notice("Synchronization is already in progress; wait for it to finish.");
            return;
        }
        if self.read_only {
            self.set_notice("Read-only mode: directory synchronization is disabled.");
            return;
        }
        if self.panel_connections.iter().any(Option::is_some) {
            self.set_notice(
                "Directory synchronization is only available when both panels use the local backend.",
            );
            return;
        }
        let left = self.panels[PanelId::Left.index()]
            .current_directory()
            .map(Path::to_path_buf);
        let right = self.panels[PanelId::Right.index()]
            .current_directory()
            .map(Path::to_path_buf);
        let (Some(left), Some(right)) = (left, right) else {
            self.set_notice("Both panels need a directory to synchronize.");
            return;
        };
        if left == right {
            self.set_notice(
                "Both panels show the same directory; choose two different directories to synchronize.",
            );
            return;
        }
        let direction = match self.active_panel {
            PanelId::Left => SyncDirection::LeftToRight,
            PanelId::Right => SyncDirection::RightToLeft,
        };
        self.pending_sync_plan = Some(SyncRequest {
            left,
            right,
            direction,
        });
        self.pending_sync_apply = None;
        self.sync_dialog = None;
        self.context_menu = None;
        self.sync_in_progress = true;
        self.notice = Some("Comparing directories...".to_owned());
    }

    /// Shows a completed plan in the review dialog or reports planning errors.
    pub fn apply_sync_plan_result(&mut self, result: std::result::Result<SyncPlan, String>) {
        self.sync_in_progress = false;
        match result {
            Ok(plan) => {
                log_operation(
                    OperationKind::SyncPlan,
                    OperationStatus::Succeeded,
                    plan.actions
                        .iter()
                        .map(|action| action.target.clone())
                        .collect(),
                    Some(&format!("{} planned action(s)", plan.actions.len())),
                );
                self.sync_dialog = Some(SyncDialog::new(plan));
                self.notice = None;
            }
            Err(message) => {
                log_operation(
                    OperationKind::SyncPlan,
                    OperationStatus::Failed,
                    Vec::new(),
                    Some(&message),
                );
                self.sync_dialog = None;
                self.notice = Some(format!("Cannot plan synchronization: {message}"));
            }
        }
    }

    /// Reports a planning worker that could not start or returned no result.
    pub fn finish_sync_plan_failure(&mut self, message: impl Into<String>) {
        let message = message.into();
        log_operation(
            OperationKind::SyncPlan,
            OperationStatus::Failed,
            Vec::new(),
            Some(&message),
        );
        self.sync_in_progress = false;
        self.sync_dialog = None;
        self.notice = Some(message);
    }

    /// Refuses a forged synchronization planning request in read-only mode.
    pub fn refuse_sync_plan_read_only(&mut self, paths: Vec<PathBuf>) {
        log_operation(
            OperationKind::SyncPlan,
            OperationStatus::Refused,
            paths,
            Some("read-only mode: directory synchronization is disabled"),
        );
        self.sync_in_progress = false;
        self.sync_dialog = None;
        self.notice = Some("Read-only mode: directory synchronization is disabled.".to_owned());
    }

    /// Closes the synchronization dialog without touching either directory.
    fn cancel_sync_dialog(&mut self) {
        self.sync_dialog = None;
        self.notice = Some("Synchronization cancelled; no changes were made.".to_owned());
    }

    /// Applies one synchronization-dialog keystroke.
    ///
    /// Returns false when the dialog is not open, so the caller can fall back
    /// to the configured keymap. Enter reviews the plan and, when deletions
    /// are planned, opens the separate permanent-deletion confirmation.
    pub fn handle_sync_input(&mut self, input: FilterInput) -> bool {
        if self.sync_dialog.is_none() {
            return false;
        }

        let action = self
            .sync_dialog
            .as_mut()
            .map_or(SyncDialogAction::Cancel, |dialog| {
                dialog.handle_input(input)
            });

        match action {
            SyncDialogAction::Continue => {}
            SyncDialogAction::Apply => self.submit_sync_apply(),
            SyncDialogAction::Cancel => self.cancel_sync_dialog(),
        }

        true
    }

    fn submit_sync_apply(&mut self) {
        if self.pending_sync_apply.is_some() {
            return;
        }
        if self.read_only {
            if let Some(dialog) = self.sync_dialog.as_mut() {
                dialog.set_error("Read-only mode: directory synchronization is disabled.");
            }
            return;
        }
        let Some(dialog) = self.sync_dialog.as_ref() else {
            return;
        };
        let plan = dialog.plan().clone();
        if !plan.is_applicable() {
            return;
        }
        let confirm_deletions = plan.has_deletions() && dialog.is_confirming_delete();
        if plan.has_deletions() && !confirm_deletions {
            return;
        }
        let backend_panel = match plan.direction {
            SyncDirection::LeftToRight => PanelId::Left,
            SyncDirection::RightToLeft => PanelId::Right,
        };
        self.pending_sync_apply = Some(SyncApplyRequest {
            backend_panel,
            plan,
            confirm_deletions,
        });
        self.sync_in_progress = true;
        self.sync_dialog = None;
        self.notice = Some("Synchronizing directories...".to_owned());
    }

    /// Applies the result of a background synchronization execution.
    ///
    /// Both panels reload so listings show exactly what reached the target.
    /// A mid-operation failure states how many actions completed, the exact
    /// failed action and that later actions were not attempted.
    pub fn apply_sync_outcome(&mut self, outcome: SyncExecutionOutcome) {
        self.sync_in_progress = false;
        self.sync_dialog = None;
        for id in PanelId::ALL {
            self.panels[id.index()].request_reload();
        }
        match outcome {
            SyncExecutionOutcome::Completed { applied, deleted } => {
                log_operation(
                    OperationKind::SyncApply,
                    OperationStatus::Succeeded,
                    Vec::new(),
                    Some(&format!(
                        "{applied} action(s) applied, {deleted} permanent deletion(s)"
                    )),
                );
                self.notice = Some(format!(
                    "Synchronization complete: {applied} action(s) applied, {deleted} permanent deletion(s)."
                ));
            }
            SyncExecutionOutcome::Refused { message } => {
                log_operation(
                    OperationKind::SyncApply,
                    OperationStatus::Refused,
                    Vec::new(),
                    Some(&message),
                );
                self.notice = Some(format!("Synchronization refused: {message}"));
            }
            SyncExecutionOutcome::Failed {
                applied,
                action,
                message,
            } => {
                log_operation(
                    OperationKind::SyncApply,
                    OperationStatus::Failed,
                    vec![action.target.clone()],
                    Some(&message),
                );
                self.notice = Some(format!(
                    "Synchronization stopped after {applied} action(s) at {} {}: {message}. Later actions were not attempted.",
                    action.kind.label(),
                    action.target.display()
                ));
            }
        }
    }

    /// Reports a synchronization worker that could not start or returned no result.
    pub fn finish_sync_failure(&mut self, message: impl Into<String>) {
        let message = message.into();
        log_operation(
            OperationKind::SyncApply,
            OperationStatus::Failed,
            Vec::new(),
            Some(&message),
        );
        self.sync_in_progress = false;
        self.sync_dialog = None;
        self.notice = Some(message);
    }

    /// Refuses a forged synchronization execution request in read-only mode.
    pub fn refuse_sync_apply_read_only(&mut self, paths: Vec<PathBuf>) {
        log_operation(
            OperationKind::SyncApply,
            OperationStatus::Refused,
            paths,
            Some("read-only mode: directory synchronization is disabled"),
        );
        self.sync_in_progress = false;
        self.sync_dialog = None;
        self.notice = Some("Read-only mode: directory synchronization is disabled.".to_owned());
    }

    /// Applies one search-dialog keystroke.
    ///
    /// Returns false when the dialog is not open, so the caller can fall back
    /// to the configured keymap.
    pub fn handle_search_input(&mut self, input: SearchInput) -> bool {
        if self.search_dialog.is_none() {
            return false;
        }

        let action = self
            .search_dialog
            .as_mut()
            .map_or(SearchDialogAction::Cancel, |dialog| {
                dialog.handle_input(input)
            });

        match action {
            SearchDialogAction::Continue => {}
            SearchDialogAction::Run => self.submit_search(),
            SearchDialogAction::Save => self.save_search_filter(),
            SearchDialogAction::Cancel => {
                self.search_dialog = None;
                self.notice = None;
            }
        }

        true
    }

    fn submit_search(&mut self) {
        if self.pending_search.is_some() {
            return;
        }
        let Some(dialog) = self.search_dialog.as_ref() else {
            return;
        };

        let root = self.panels[self.active_panel.index()]
            .current_directory()
            .map(Path::to_path_buf);
        let Some(root) = root else {
            if let Some(dialog) = self.search_dialog.as_mut() {
                dialog.set_error("No active directory to search.");
            }
            return;
        };
        let current_file = self.panels[self.active_panel.index()]
            .current_entry(self.show_hidden)
            .filter(|entry| !entry.is_dir)
            .map(|entry| entry.path.clone());
        let tools = external_tools(&self.config);
        let request = dialog.build_request(&root, current_file.as_deref(), &tools);

        match request {
            Ok(request) => {
                self.pending_search = Some(request);
                self.search_dialog = None;
                self.notice = Some("Starting search...".to_owned());
            }
            Err(message) => {
                if let Some(dialog) = self.search_dialog.as_mut() {
                    dialog.set_error(message);
                }
            }
        }
    }

    fn save_search_filter(&mut self) {
        let filter = {
            let Some(dialog) = self.search_dialog.as_mut() else {
                return;
            };
            match dialog.to_saved_filter() {
                Ok(filter) => filter,
                Err(message) => {
                    dialog.set_error(message);
                    return;
                }
            }
        };

        match self.store_saved_filter(filter.clone()) {
            Ok(()) => {
                if let Some(dialog) = self.search_dialog.as_mut() {
                    dialog.clear_error();
                }
                self.notice = Some(format!("Saved filter '{}'.", filter.name));
            }
            Err(message) => {
                if let Some(dialog) = self.search_dialog.as_mut() {
                    dialog.set_error(message);
                }
            }
        }
    }

    /// Stores one validated saved filter without losing other configured
    /// filters or changing anything when validation fails (feature 086).
    fn store_saved_filter(&mut self, filter: SavedFilter) -> std::result::Result<(), String> {
        let mut candidate = self.config.clone();
        if let Some(existing) = candidate
            .search
            .saved_filters
            .iter_mut()
            .find(|existing| existing.name == filter.name)
        {
            *existing = filter;
        } else {
            candidate.search.saved_filters.push(filter);
        }
        candidate.validate().map_err(|error| error.to_string())?;
        self.config = candidate;
        Ok(())
    }

    /// Shows the finished background task in the virtual results panel.
    pub fn apply_search_outcome(&mut self, outcome: SearchOutcome) {
        if outcome.entries.is_empty() && !outcome.errors.is_empty() {
            self.notice = Some(format!("Task failed: {}", outcome.errors[0]));
        } else {
            self.notice = None;
        }
        self.virtual_panel = Some(VirtualPanel::new(
            outcome.title,
            outcome.entries,
            outcome.summary,
            outcome.errors,
        ));
        if let Some(panel) = self.virtual_panel.as_mut() {
            panel.set_visible_rows(14);
        }
    }

    /// Reports a worker that could not start or ended without a result.
    pub fn finish_search_failure(&mut self, message: impl Into<String>) {
        let message = message.into();
        self.notice = Some(message.clone());
        self.virtual_panel = Some(VirtualPanel::new(
            "Search",
            Vec::new(),
            "Task failed.",
            vec![message],
        ));
    }

    /// Applies one virtual results panel keystroke.
    ///
    /// Returns false when the panel is not open, so the caller can fall back
    /// to the configured keymap.
    pub fn handle_virtual_panel_input(&mut self, input: VirtualPanelInput) -> bool {
        if self.archive_panel.is_some() {
            return self.handle_archive_panel_input(input);
        }
        if self.virtual_panel.is_none() {
            return false;
        }

        match input {
            VirtualPanelInput::Up => self.move_virtual(Motion::Up),
            VirtualPanelInput::Down => self.move_virtual(Motion::Down),
            VirtualPanelInput::PageUp => self.move_virtual(Motion::PageUp),
            VirtualPanelInput::PageDown => self.move_virtual(Motion::PageDown),
            VirtualPanelInput::Home => self.move_virtual(Motion::Home),
            VirtualPanelInput::End => self.move_virtual(Motion::End),
            VirtualPanelInput::Open => self.open_virtual_result(),
            VirtualPanelInput::ToggleMark | VirtualPanelInput::Parent => {}
            VirtualPanelInput::Close => {
                self.virtual_panel = None;
                self.notice = None;
            }
        }

        true
    }

    /// Applies one archive-browser keystroke while the virtual archive panel
    /// is open. Closing it returns to the untouched original panel, so marks
    /// and the quick filter are preserved.
    fn handle_archive_panel_input(&mut self, input: VirtualPanelInput) -> bool {
        if self.archive_panel.is_none() {
            return false;
        }

        match input {
            VirtualPanelInput::Up => self.move_archive(Motion::Up),
            VirtualPanelInput::Down => self.move_archive(Motion::Down),
            VirtualPanelInput::PageUp => self.move_archive(Motion::PageUp),
            VirtualPanelInput::PageDown => self.move_archive(Motion::PageDown),
            VirtualPanelInput::Home => self.move_archive(Motion::Home),
            VirtualPanelInput::End => self.move_archive(Motion::End),
            VirtualPanelInput::Open => self.open_archive_entry(),
            VirtualPanelInput::ToggleMark => {
                let toggled = self
                    .archive_panel
                    .as_mut()
                    .is_some_and(ArchivePanel::toggle_mark);
                if toggled {
                    self.notice = None;
                } else {
                    self.set_notice("There is no archive entry to mark.");
                }
            }
            VirtualPanelInput::Parent => {
                let moved = self
                    .archive_panel
                    .as_mut()
                    .is_some_and(ArchivePanel::go_parent);
                if moved {
                    self.notice = None;
                } else {
                    self.set_notice("Already at the archive root.");
                }
            }
            VirtualPanelInput::Close => {
                self.archive_panel = None;
                self.notice = None;
            }
        }

        true
    }

    fn move_archive(&mut self, motion: Motion) {
        if let Some(panel) = self.archive_panel.as_mut() {
            panel.move_cursor(motion);
        }
        self.notice = None;
    }

    fn open_archive_entry(&mut self) {
        let Some(panel) = self.archive_panel.as_mut() else {
            return;
        };
        let current = panel.current().cloned();
        match current {
            None => self.set_notice("There is no archive entry to open."),
            Some(row) if row.is_directory => {
                if panel.enter_selected() {
                    self.notice = None;
                }
            }
            Some(row) => self.set_notice(format!(
                "Archive entry '{}' is a file; extract it to open.",
                row.relative_path.display()
            )),
        }
    }

    fn move_virtual(&mut self, motion: Motion) {
        if let Some(panel) = self.virtual_panel.as_mut() {
            panel.move_cursor(motion);
        }
    }

    fn open_virtual_result(&mut self) {
        let Some(entry) = self
            .virtual_panel
            .as_ref()
            .and_then(VirtualPanel::current)
            .cloned()
        else {
            self.set_notice("There is no result to open.");
            return;
        };

        if entry.is_directory {
            self.virtual_panel = None;
            self.active_panel_mut().visit_directory(entry.path);
            self.notice = None;
            return;
        }

        let Some(parent) = entry.path.parent().map(Path::to_path_buf) else {
            self.set_notice(format!(
                "Result {} has no parent directory.",
                entry.path.display()
            ));
            return;
        };
        self.virtual_panel = None;
        let show_hidden = self.show_hidden;
        let panel = self.active_panel_mut();
        if panel.is_current_directory(&parent) {
            if !panel.focus_path(&entry.path, show_hidden) {
                panel.request_reload();
                panel.request_focus(entry.path);
            }
        } else {
            panel.visit_directory(parent);
            panel.request_focus(entry.path);
        }
        self.notice = None;
    }

    fn open_selected_favorite(&mut self) {
        let Some(favorite) = self.favorites.get(self.favorites_cursor).cloned() else {
            self.favorites_open = false;
            return;
        };

        self.favorites_open = false;
        self.active_panel_mut().visit_directory(favorite.path);
        self.notice = None;
    }

    fn show_file_info(&mut self) {
        if self.file_info().is_none() {
            self.set_notice("No entry selected to show information for.");
            return;
        }
        self.info_open = true;
        self.notice = None;
    }

    fn open_config_dialog(&mut self) {
        let mut working = self.config.clone();
        working.general.show_hidden = self.show_hidden;
        self.config_dialog = Some(ConfigDialog::new(working));
        self.context_menu = None;
        self.notice = None;
    }

    /// Applies one configuration-dialog keystroke.
    ///
    /// Returns false when the dialog is not open, so the caller can fall back
    /// to the configured keymap.
    pub fn handle_config_dialog_input(&mut self, input: ConfigDialogInput) -> bool {
        if self.config_dialog.is_none() {
            return false;
        }

        match input {
            ConfigDialogInput::Up => {
                if let Some(dialog) = self.config_dialog.as_mut() {
                    dialog.move_up();
                }
            }
            ConfigDialogInput::Down => {
                if let Some(dialog) = self.config_dialog.as_mut() {
                    dialog.move_down();
                }
            }
            ConfigDialogInput::Home => {
                if let Some(dialog) = self.config_dialog.as_mut() {
                    dialog.move_home();
                }
            }
            ConfigDialogInput::End => {
                if let Some(dialog) = self.config_dialog.as_mut() {
                    dialog.move_end();
                }
            }
            ConfigDialogInput::ChangeBackward => {
                if let Some(dialog) = self.config_dialog.as_mut() {
                    dialog.change(ChangeDirection::Backward);
                }
            }
            ConfigDialogInput::ChangeForward => {
                if let Some(dialog) = self.config_dialog.as_mut() {
                    dialog.change(ChangeDirection::Forward);
                }
            }
            ConfigDialogInput::Confirm => self.apply_config_dialog(),
            ConfigDialogInput::Cancel => {
                self.config_dialog = None;
                self.notice = None;
            }
        }

        true
    }

    fn handle_config_dialog_action(&mut self, action: Action) {
        match action {
            Action::MoveUp => {
                if let Some(dialog) = self.config_dialog.as_mut() {
                    dialog.move_up();
                }
            }
            Action::MoveDown => {
                if let Some(dialog) = self.config_dialog.as_mut() {
                    dialog.move_down();
                }
            }
            Action::MoveHome => {
                if let Some(dialog) = self.config_dialog.as_mut() {
                    dialog.move_home();
                }
            }
            Action::MoveEnd => {
                if let Some(dialog) = self.config_dialog.as_mut() {
                    dialog.move_end();
                }
            }
            Action::Open => self.apply_config_dialog(),
            Action::ToggleSelection => {
                if let Some(dialog) = self.config_dialog.as_mut() {
                    dialog.change(ChangeDirection::Forward);
                }
            }
            Action::Cancel => {
                self.config_dialog = None;
                self.notice = None;
            }
            _ => {}
        }
    }

    fn apply_config_dialog(&mut self) {
        let Some(dialog) = self.config_dialog.as_mut() else {
            return;
        };

        let candidate = dialog.working().clone();
        if let Err(error) = candidate.validate() {
            dialog.set_error(error.to_string());
            return;
        }
        let keymap = match candidate.keymap() {
            Ok(keymap) => keymap,
            Err(error) => {
                dialog.set_error(error.to_string());
                return;
            }
        };

        self.apply_configuration(candidate, keymap);
        self.config_dialog = None;
        self.set_notice("Configuration applied for this session (config.toml unchanged).");
    }

    fn apply_configuration(&mut self, candidate: Config, keymap: Keymap) {
        self.config = candidate.clone();
        self.show_hidden = candidate.general.show_hidden;
        self.read_only = candidate.general.read_only;
        for panel in &mut self.panels {
            panel.set_sort_key(candidate.panels.sort_by, self.show_hidden);
            panel.reconcile(self.show_hidden);
        }
        self.columns = candidate.panels.columns.clone();
        if !self.columns.contains(&Column::Name) {
            self.columns.insert(0, Column::Name);
        }
        self.favorites = candidate
            .favorites
            .entries
            .iter()
            .map(|favorite| FavoriteDirectory {
                name: favorite.name.clone(),
                path: PathBuf::from(&favorite.path),
            })
            .collect();
        self.keymap = keymap;
    }

    /// Refuses a write operation in read-only mode with a clear notice.
    fn allow_write(&mut self, operation: &str) -> bool {
        if self.read_only {
            self.set_notice(format!("Read-only mode: {operation} is disabled."));
            return false;
        }
        true
    }

    /// Refuses an archive write operation in read-only mode.
    fn allow_archive_write(&mut self, operation: &str) -> bool {
        self.allow_write(operation)
    }

    fn start_extract_archive(&mut self) {
        if !self.allow_archive_write("archive extraction") {
            return;
        }

        let (archive, target_dir, target_panel, selected) = if let Some(panel) =
            self.archive_panel.as_ref()
        {
            let Some(selected) = panel.extraction_selection() else {
                self.set_notice("No archive entry selected for extraction.");
                return;
            };
            let target_panel = panel.source_panel().other();
            let Some(target_dir) = self.panels[target_panel.index()]
                .current_directory()
                .map(Path::to_path_buf)
            else {
                self.set_notice("The destination panel has no directory for extraction.");
                return;
            };
            (
                panel.archive_path().to_path_buf(),
                target_dir,
                target_panel,
                selected,
            )
        } else {
            let entry = self.panels[self.active_panel.index()]
                .current_entry(self.show_hidden)
                .cloned();
            match entry {
                Some(entry) if entry.kind == EntryKind::Archive => {
                    let target_panel = self.active_panel.other();
                    let Some(target_dir) = self.panels[target_panel.index()]
                        .current_directory()
                        .map(Path::to_path_buf)
                    else {
                        self.set_notice("The destination panel has no directory for extraction.");
                        return;
                    };
                    (entry.path, target_dir, target_panel, Vec::new())
                }
                Some(_) => {
                    self.set_notice("Select an archive file to extract.");
                    return;
                }
                None => {
                    self.set_notice("There is no entry to extract.");
                    return;
                }
            }
        };
        if !self.panel_is_local_or_notice(target_panel, "Archive extraction") {
            return;
        }
        self.pending_archive_request = Some(ArchiveRequest::Extract {
            archive,
            target_dir,
            selected,
            read_only: self.read_only,
        });
        self.notice = Some("Extracting archive in the background...".to_owned());
    }

    fn start_create_archive(&mut self) {
        if !self.allow_archive_write("archive creation") {
            return;
        }

        let active = self.active_panel;
        if !self.panel_is_local_or_notice(active, "Archive creation")
            || !self.panel_is_local_or_notice(active.other(), "Archive creation")
        {
            return;
        }
        let Some(source_dir) = self.panels[active.index()]
            .current_directory()
            .map(Path::to_path_buf)
        else {
            self.set_notice("The active panel has no directory to archive.");
            return;
        };
        let Some(target_dir) = self.panels[active.other().index()]
            .current_directory()
            .map(Path::to_path_buf)
        else {
            self.set_notice("The other panel has no directory for the archive.");
            return;
        };
        let base = source_dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "archive".to_owned());
        let archive_path = target_dir.join(format!("{base}.zip"));
        self.pending_archive_request = Some(ArchiveRequest::Create {
            format: CreateFormat::Zip,
            source_dir,
            archive_path: archive_path.clone(),
            read_only: self.read_only,
        });
        self.notice = Some(format!(
            "Creating archive {} in the background...",
            archive_path.display()
        ));
    }

    fn start_add_to_archive(&mut self) {
        if !self.allow_archive_write("adding to archives") {
            return;
        }

        let (archive_path, source_panel) = if let Some(panel) = self.archive_panel.as_ref() {
            (panel.archive_path().to_path_buf(), panel.source_panel())
        } else {
            let panel = self.panel(self.active_panel);
            let current = panel.current_entry(self.show_hidden).cloned();
            if let Some(entry) = current.filter(|entry| entry.kind == EntryKind::Archive) {
                (entry.path, self.active_panel)
            } else {
                let marked: Vec<PathBuf> = panel.marked_paths().map(Path::to_path_buf).collect();
                let marked_archives: Vec<PathBuf> = marked
                    .into_iter()
                    .filter(|path| {
                        panel
                            .entries()
                            .iter()
                            .any(|entry| entry.path == *path && entry.kind == EntryKind::Archive)
                    })
                    .collect();
                if marked_archives.len() == 1 {
                    (marked_archives[0].clone(), self.active_panel)
                } else {
                    self.set_notice(
                        "Select an archive file or mark exactly one archive to add to.",
                    );
                    return;
                }
            }
        };
        if !self.panel_is_local_or_notice(source_panel, "Adding to archives") {
            return;
        }

        let panel = self.panel(source_panel);
        let sources: Vec<PathBuf> = panel
            .marked_paths()
            .filter(|path| *path != archive_path.as_path())
            .map(Path::to_path_buf)
            .collect();
        if sources.is_empty() {
            self.set_notice(format!(
                "Mark entries to add to {}.",
                archive_path.display()
            ));
            return;
        }
        self.pending_archive_request = Some(ArchiveRequest::Add {
            archive_path: archive_path.clone(),
            sources,
            read_only: self.read_only,
        });
        self.notice = Some(format!(
            "Adding entries to {} in the background...",
            archive_path.display()
        ));
    }

    fn start_test_archive(&mut self) {
        let panel = self
            .archive_panel
            .as_ref()
            .map(ArchivePanel::source_panel)
            .unwrap_or(self.active_panel);
        if !self.panel_is_local_or_notice(panel, "Archive integrity test") {
            return;
        }
        let archive_path = if let Some(panel) = self.archive_panel.as_ref() {
            Some(panel.archive_path().to_path_buf())
        } else {
            let panel = self.panel(self.active_panel);
            let current = panel.current_entry(self.show_hidden).cloned();
            if let Some(entry) = current.filter(|entry| entry.kind == EntryKind::Archive) {
                Some(entry.path)
            } else {
                let marked: Vec<PathBuf> = panel.marked_paths().map(Path::to_path_buf).collect();
                let marked_archives: Vec<PathBuf> = marked
                    .into_iter()
                    .filter(|path| {
                        panel
                            .entries()
                            .iter()
                            .any(|entry| entry.path == *path && entry.kind == EntryKind::Archive)
                    })
                    .collect();
                if marked_archives.len() == 1 {
                    Some(marked_archives[0].clone())
                } else {
                    None
                }
            }
        };

        let Some(archive_path) = archive_path else {
            self.set_notice("Select an archive file or mark exactly one archive to test.");
            return;
        };
        self.pending_archive_request = Some(ArchiveRequest::Test {
            archive_path: archive_path.clone(),
        });
        self.notice = Some(format!(
            "Testing archive {} in the background...",
            archive_path.display()
        ));
    }

    /// Applies a finished background archive operation.
    pub fn apply_archive_outcome(&mut self, outcome: ArchiveOutcome) {
        match outcome.result {
            Ok(message) => {
                if let Some(panel) = self.archive_panel.as_mut() {
                    panel.clear_error();
                }
                self.notice = Some(message);
                if outcome.refresh_panels {
                    self.refresh_panels();
                }
            }
            Err(message) => {
                if let Some(panel) = self.archive_panel.as_mut() {
                    panel.set_error(message.clone());
                }
                self.notice = Some(message);
            }
        }
    }

    /// Reports an archive worker that could not start or ended without a result.
    pub fn finish_archive_failure(&mut self, message: impl Into<String>) {
        let message = message.into();
        if let Some(panel) = self.archive_panel.as_mut() {
            panel.set_error(message.clone());
        }
        self.notice = Some(message);
    }

    fn open_palette(&mut self) {
        let items = all_command_items(&self.keymap, &self.config.custom_actions.entries);
        self.palette = Some(CommandPalette::new(items));
        self.context_menu = None;
        self.notice = None;
    }

    fn open_context_menu(&mut self, pointer: PointerEvent, viewport: Rect) {
        let (panels, _) = geometry::split(viewport);
        let Some((id, area)) = geometry::panel_at(panels, pointer.column, pointer.row) else {
            self.context_menu = None;
            return;
        };

        self.set_active_panel(id);
        let show_hidden = self.show_hidden;
        let inner = geometry::inner(area);
        let scroll = self.panel(id).scroll();
        if let Some(index) = geometry::entry_index(inner, scroll, pointer.row) {
            if index < self.panel(id).visible_len(show_hidden) {
                self.panel_mut(id).set_cursor(index, show_hidden);
            }
        }

        let entry = self.panel(id).current_entry(show_hidden).cloned();
        let items = if let Some(entry) = entry {
            entry_context_items(
                &self.keymap,
                &self.config.custom_actions.entries,
                &self.config.context_menus.entries,
                entry.is_directory(),
            )
        } else {
            panel_context_items(
                &self.keymap,
                &self.config.custom_actions.entries,
                &self.config.context_menus.entries,
            )
        };

        if items.is_empty() {
            self.context_menu = None;
            self.set_notice("No actions available.");
            return;
        }

        self.context_menu = Some(ContextMenu::new(items, pointer.column, pointer.row));
        self.notice = None;
    }

    fn handle_context_menu_action(&mut self, action: Action) {
        match action {
            Action::MoveUp => {
                if let Some(menu) = self.context_menu.as_mut() {
                    menu.move_up();
                }
            }
            Action::MoveDown => {
                if let Some(menu) = self.context_menu.as_mut() {
                    menu.move_down();
                }
            }
            Action::MoveHome => {
                if let Some(menu) = self.context_menu.as_mut() {
                    menu.move_home();
                }
            }
            Action::MoveEnd => {
                if let Some(menu) = self.context_menu.as_mut() {
                    menu.move_end();
                }
            }
            Action::Open => {
                let command = self
                    .context_menu
                    .as_ref()
                    .and_then(|menu| menu.selected().map(|item| item.command.clone()));
                self.context_menu = None;
                if let Some(command) = command {
                    self.notice = None;
                    self.execute_command(command);
                }
            }
            Action::Cancel => {
                self.context_menu = None;
                self.notice = None;
            }
            _ => {}
        }
    }

    /// Shows a short feedback message in the status line.
    pub fn set_notice(&mut self, message: impl Into<String>) {
        self.notice = Some(message.into());
    }

    /// Removes any status notice.
    pub fn clear_notice(&mut self) {
        self.notice = None;
    }
}

/// Formats the exact result of a failed batch rename or undo execution.
fn format_batch_failure(
    failure: &ExecutionFailure,
    recovery: &[RecoveryIssue],
    items: &[ItemState],
) -> String {
    let mut message = failure.to_string();
    if !recovery.is_empty() {
        message.push_str(" Recovery problems:");
        for issue in recovery {
            message.push_str(&format!(" {issue};"));
        }
    }
    message.push_str(" State:");
    for item in items {
        message.push_str(&format!(
            " \"{}\" -> \"{}\" is now \"{}\" ({});",
            item.original,
            item.target,
            item.current,
            if item.restored {
                "restored"
            } else {
                "not restored"
            }
        ));
    }
    message
}

/// User-facing reason for a failed creation.
fn create_error_message(kind: CreateKind, target: &Path, error: &CoreError) -> String {
    match error {
        CoreError::Io { source, .. } if source.kind() == ErrorKind::AlreadyExists => {
            format!(
                "A {} named {} already exists.",
                kind.noun(),
                target.display()
            )
        }
        _ => format!(
            "Cannot create {} {}: {error}",
            kind.noun(),
            target.display()
        ),
    }
}

/// True when a backend rejected the operation because the target exists.
fn is_target_exists_error(error: &CoreError) -> bool {
    matches!(
        error,
        CoreError::Io { source, .. } if source.kind() == ErrorKind::AlreadyExists
    )
}

/// Builds the replacement confirmation with the exact target path.
fn replacement_confirmation(target: &Path, replacement: &str) -> ConfirmDialog {
    ConfirmDialog::new(
        "Replace existing entry?",
        format!(
            "{} already exists. Do you want to {replacement}?",
            target.display()
        ),
    )
}

/// User-facing reason for a failed rename.
fn rename_error_message(target: &Path, error: &CoreError) -> String {
    match error {
        CoreError::Io { source, .. } if source.kind() == ErrorKind::AlreadyExists => {
            format!(
                "A file or directory named {} already exists.",
                target.display()
            )
        }
        CoreError::Refused { reason } => format!("Rename refused: {reason}."),
        _ => format!("Cannot rename to {}: {error}", target.display()),
    }
}

/// User-facing reason for a failed copy.
fn copy_error_message(target: &Path, error: &CoreError) -> String {
    match error {
        CoreError::Io { source, .. } if source.kind() == ErrorKind::AlreadyExists => {
            format!(
                "A file or directory named {} already exists.",
                target.display()
            )
        }
        CoreError::Refused { reason } => format!("Copy refused: {reason}."),
        _ => format!("Cannot copy to {}: {error}", target.display()),
    }
}

/// User-facing reason for a failed symbolic or hard link.
fn link_error_message(kind: LinkKind, link: &Path, error: &CoreError) -> String {
    match error {
        CoreError::Io { source, .. } if source.kind() == ErrorKind::AlreadyExists => {
            format!(
                "A file or directory named {} already exists.",
                link.display()
            )
        }
        CoreError::Refused { reason } => format!("{} refused: {reason}.", kind.noun()),
        _ => format!(
            "Cannot create {} at {}: {error}",
            kind.noun(),
            link.display()
        ),
    }
}

/// User-facing reason for a failed permission or ownership change.
fn permission_error_message(kind: PermissionKind, target: &Path, error: &CoreError) -> String {
    format!(
        "Cannot change {} of {}: {error}",
        kind.noun(),
        target.display()
    )
}

fn permission_sudo_description(request: &PermissionRequest) -> String {
    match request.change {
        PermissionChange::Mode(mode) => format!("chmod {mode:04o}"),
        PermissionChange::Owner { uid, gid } => format!("chown {uid}:{gid}"),
    }
}

/// Builds literal arguments for one confirmed sudo chmod/chown request.
pub fn sudo_permission_arguments(request: &PermissionRequest) -> Vec<OsString> {
    let mut arguments = vec![OsString::from("--")];
    match request.change {
        PermissionChange::Mode(mode) => {
            arguments.extend([
                OsString::from("chmod"),
                OsString::from("--"),
                OsString::from(format!("{mode:04o}")),
            ]);
        }
        PermissionChange::Owner { uid, gid } => {
            arguments.extend([
                OsString::from("chown"),
                OsString::from("--"),
                OsString::from(format!("{uid}:{gid}")),
            ]);
        }
    }
    arguments.push(request.target.as_os_str().to_os_string());
    arguments
}

/// User-facing reason for a failed move.
fn move_error_message(target: &Path, error: &CoreError) -> String {
    match error {
        CoreError::Io { source, .. } if source.kind() == ErrorKind::AlreadyExists => {
            format!(
                "A file or directory named {} already exists.",
                target.display()
            )
        }
        CoreError::Refused { reason } => format!("Move refused: {reason}."),
        _ => format!("Cannot move to {}: {error}", target.display()),
    }
}

fn log_operation(
    operation: OperationKind,
    status: OperationStatus,
    paths: Vec<PathBuf>,
    detail: Option<&str>,
) {
    OperationLogEntry::new(operation, status, paths, detail).emit();
}

fn result_status<T>(result: &Result<T>) -> OperationStatus {
    match result {
        Ok(_) => OperationStatus::Succeeded,
        Err(CoreError::ReadOnly { .. }) => OperationStatus::Refused,
        Err(_) => OperationStatus::Failed,
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::CommandItem;
    use crate::panel::PanelEntry;
    use crate::permission_dialog::OwnerField;
    use crate::theme::EntryKind;
    use crate::virtual_panel::ResultEntry;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::path::Path;

    fn viewport() -> Rect {
        Rect::new(0, 0, 80, 24)
    }

    fn app_with(count: usize) -> App {
        let mut app = App::new();
        app.panel_mut(PanelId::Left).set_entries(
            (0..count)
                .map(|index| PanelEntry::new(format!("file{index}"), EntryKind::Regular))
                .collect(),
        );
        app.set_viewport(viewport());
        app
    }

    #[test]
    fn left_panel_starts_active() {
        let app = App::new();

        assert_eq!(app.active_panel(), PanelId::Left);
        assert!(!app.is_quitting());
        assert!(!app.show_hidden());
        assert!(app.notice().is_none());
        assert!(app.panel(PanelId::Left).is_empty(false));
        assert!(app.panel(PanelId::Right).is_empty(false));
    }

    #[test]
    fn switching_panel_toggles_between_the_two() {
        let mut app = App::new();

        app.handle_action(Action::SwitchPanel);
        assert_eq!(app.active_panel(), PanelId::Right);

        app.handle_action(Action::SwitchPanel);
        assert_eq!(app.active_panel(), PanelId::Left);
    }

    #[test]
    fn set_active_panel_is_idempotent() {
        let mut app = App::new();

        app.set_active_panel(PanelId::Right);
        app.set_active_panel(PanelId::Right);

        assert_eq!(app.active_panel(), PanelId::Right);
    }

    #[test]
    fn cancel_quits_while_no_dialog_exists() {
        let mut app = App::new();

        app.handle_action(Action::Cancel);

        assert!(app.is_quitting());
    }

    #[test]
    fn navigation_moves_only_the_active_panel() {
        let mut app = app_with(5);

        app.handle_action(Action::MoveDown);
        app.handle_action(Action::MoveDown);

        assert_eq!(app.panel(PanelId::Left).cursor(), 2);
        assert_eq!(app.panel(PanelId::Right).cursor(), 0);
    }

    #[test]
    fn navigation_actions_cover_home_end_and_pages() {
        let mut app = app_with(50);

        app.handle_action(Action::MoveEnd);
        assert_eq!(app.panel(PanelId::Left).cursor(), 49);

        app.handle_action(Action::MoveHome);
        assert_eq!(app.panel(PanelId::Left).cursor(), 0);

        app.handle_action(Action::MovePageDown);
        assert_eq!(
            app.panel(PanelId::Left).cursor(),
            21,
            "the viewport has 21 inner rows"
        );

        app.handle_action(Action::MovePageUp);
        assert_eq!(app.panel(PanelId::Left).cursor(), 0);
    }

    #[test]
    fn each_panel_keeps_its_own_cursor() {
        let mut app = app_with(5);
        app.panel_mut(PanelId::Right).set_entries(vec![
            PanelEntry::new("a", EntryKind::Regular),
            PanelEntry::new("b", EntryKind::Regular),
        ]);

        app.handle_action(Action::MoveDown);
        app.handle_action(Action::SwitchPanel);
        app.handle_action(Action::MoveDown);

        assert_eq!(app.panel(PanelId::Left).cursor(), 1);
        assert_eq!(app.panel(PanelId::Right).cursor(), 1);
    }

    #[test]
    fn space_marks_the_active_entry() {
        let mut app = app_with(3);
        app.handle_action(Action::MoveDown);

        app.handle_action(Action::ToggleSelection);

        assert!(app.panel(PanelId::Left).is_marked(Path::new("file1")));
        assert_eq!(app.panel(PanelId::Left).marked_count(), 1);
        assert!(!app.panel(PanelId::Right).is_marked(Path::new("file1")));
    }

    #[test]
    fn toggle_hidden_updates_both_panels_and_state() {
        let mut app = App::new();
        for id in PanelId::ALL {
            app.panel_mut(id).set_entries(vec![
                PanelEntry::new("visible", EntryKind::Regular),
                PanelEntry::new(".hidden", EntryKind::Regular),
            ]);
        }
        app.set_viewport(viewport());

        assert_eq!(app.panel(PanelId::Left).visible_len(app.show_hidden()), 1);

        app.handle_action(Action::ToggleHidden);

        assert!(app.show_hidden());
        assert_eq!(app.panel(PanelId::Left).visible_len(app.show_hidden()), 2);
        assert_eq!(app.panel(PanelId::Right).visible_len(app.show_hidden()), 2);
    }

    #[test]
    fn run_on_a_non_executable_reports_a_notice() {
        let mut app = app_with(1);

        app.handle_action(Action::Run);
        assert!(
            app.notice().is_some_and(|text| text.contains("executable")),
            "notice: {:?}",
            app.notice()
        );
        assert!(!app.run_confirm_open());
        assert!(app.take_open_request().is_none());

        app.handle_action(Action::MoveDown);
        assert!(app.notice().is_none(), "navigation clears the notice");

        app.handle_action(Action::CommandPalette);
        assert!(app.palette_open());
        assert!(app.notice().is_none());
    }

    #[test]
    fn pointer_click_activates_the_panel_and_selects_the_row() {
        let mut app = App::new();
        for id in PanelId::ALL {
            app.panel_mut(id).set_entries(
                (0..5)
                    .map(|index| PanelEntry::new(format!("file{index}"), EntryKind::Regular))
                    .collect(),
            );
        }
        app.set_viewport(viewport());

        app.handle_pointer(
            PointerEvent {
                column: 45,
                row: 3,
                kind: PointerKind::Click,
            },
            viewport(),
        );

        assert_eq!(app.active_panel(), PanelId::Right);
        assert_eq!(app.panel(PanelId::Right).cursor(), 2);
        assert_eq!(app.panel(PanelId::Left).cursor(), 0);
    }

    #[test]
    fn clicking_a_border_activates_without_moving_the_cursor() {
        let mut app = app_with(3);

        app.handle_pointer(
            PointerEvent {
                column: 0,
                row: 0,
                kind: PointerKind::Click,
            },
            viewport(),
        );

        assert_eq!(app.active_panel(), PanelId::Left);
        assert_eq!(app.panel(PanelId::Left).cursor(), 0);
    }

    #[test]
    fn clicking_below_the_last_entry_does_not_move_the_cursor() {
        let mut app = app_with(3);

        app.handle_pointer(
            PointerEvent {
                column: 2,
                row: 10,
                kind: PointerKind::Click,
            },
            viewport(),
        );

        assert_eq!(app.panel(PanelId::Left).cursor(), 0);
    }

    #[test]
    fn wheel_scrolls_the_panel_under_the_pointer_without_activating_it() {
        let mut app = app_with(5);
        app.set_active_panel(PanelId::Right);

        app.handle_pointer(
            PointerEvent {
                column: 2,
                row: 3,
                kind: PointerKind::ScrollDown,
            },
            viewport(),
        );

        assert_eq!(app.panel(PanelId::Left).cursor(), 1);
        assert_eq!(app.active_panel(), PanelId::Right);

        app.handle_pointer(
            PointerEvent {
                column: 2,
                row: 3,
                kind: PointerKind::ScrollUp,
            },
            viewport(),
        );

        assert_eq!(app.panel(PanelId::Left).cursor(), 0);
    }

    #[test]
    fn clicks_on_the_status_line_are_ignored() {
        let mut app = app_with(3);

        app.handle_pointer(
            PointerEvent {
                column: 10,
                row: 23,
                kind: PointerKind::Click,
            },
            viewport(),
        );

        assert_eq!(app.active_panel(), PanelId::Left);
        assert_eq!(app.panel(PanelId::Left).cursor(), 0);
    }

    #[test]
    fn panels_are_stored_separately() {
        let mut app = App::new();
        app.panel_mut(PanelId::Right)
            .set_entries(vec![PanelEntry::new("only-right.txt", EntryKind::Regular)]);

        assert!(app.panel(PanelId::Left).is_empty(false));
        assert_eq!(app.panel(PanelId::Right).visible_len(false), 1);
    }

    #[test]
    fn options_configure_sorting_columns_and_hidden_files() {
        let app = App::with_options(ShellOptions {
            show_hidden: true,
            sort_by: SortKey::Size,
            columns: vec![Column::Size, Column::Name],
            ..ShellOptions::default()
        });

        assert!(app.show_hidden());
        assert_eq!(app.columns(), &[Column::Size, Column::Name]);
        assert_eq!(app.panel(PanelId::Left).sort_key(), SortKey::Size);
        assert_eq!(app.panel(PanelId::Right).sort_key(), SortKey::Size);
    }

    #[test]
    fn name_column_is_always_available_even_from_partial_options() {
        let app = App::with_options(ShellOptions {
            columns: vec![Column::Size],
            ..ShellOptions::default()
        });

        assert_eq!(app.columns(), &[Column::Name, Column::Size]);
    }

    #[test]
    fn cycle_sort_changes_only_the_active_panel() {
        let mut app = app_with(3);

        app.handle_action(Action::CycleSort);

        assert_eq!(app.panel(PanelId::Left).sort_key(), SortKey::Size);
        assert_eq!(app.panel(PanelId::Right).sort_key(), SortKey::Name);

        app.handle_action(Action::SwitchPanel);
        app.handle_action(Action::CycleSort);

        assert_eq!(app.panel(PanelId::Left).sort_key(), SortKey::Size);
        assert_eq!(app.panel(PanelId::Right).sort_key(), SortKey::Size);
    }

    #[test]
    fn quick_filter_edits_then_keeps_the_filter() {
        let mut app = app_with(3);
        app.panel_mut(PanelId::Left).set_entries(vec![
            PanelEntry::new("alpha", EntryKind::Regular),
            PanelEntry::new("beta", EntryKind::Regular),
            PanelEntry::new("gamma", EntryKind::Regular),
        ]);

        app.handle_action(Action::QuickFilter);
        assert!(app.filter_editing());

        assert!(app.handle_filter_input(FilterInput::Char('a')));
        assert!(app.handle_filter_input(FilterInput::Char('m')));
        assert_eq!(app.panel(PanelId::Left).filter(), "am");

        assert!(app.handle_filter_input(FilterInput::Backspace));
        assert_eq!(app.panel(PanelId::Left).filter(), "a");
        assert_eq!(app.panel(PanelId::Left).visible_len(app.show_hidden()), 3);

        assert!(app.handle_filter_input(FilterInput::Confirm));
        assert!(!app.filter_editing());
        assert_eq!(app.panel(PanelId::Left).filter(), "a");
    }

    #[test]
    fn cancelling_the_filter_clears_it_without_quitting() {
        let mut app = app_with(3);
        app.handle_action(Action::QuickFilter);
        app.handle_filter_input(FilterInput::Char('x'));

        assert!(app.handle_filter_input(FilterInput::Cancel));

        assert!(!app.filter_editing());
        assert_eq!(app.panel(PanelId::Left).filter(), "");
        assert!(!app.is_quitting());
    }

    #[test]
    fn quick_filter_only_affects_the_active_panel() {
        let mut app = App::new();
        for id in PanelId::ALL {
            app.panel_mut(id).set_entries(vec![
                PanelEntry::new("alpha", EntryKind::Regular),
                PanelEntry::new("beta", EntryKind::Regular),
            ]);
        }

        app.handle_action(Action::QuickFilter);
        app.handle_filter_input(FilterInput::Char('b'));

        assert_eq!(app.panel(PanelId::Left).visible_len(false), 1);
        assert_eq!(app.panel(PanelId::Right).visible_len(false), 2);
    }

    #[test]
    fn filter_input_is_ignored_when_not_editing() {
        let mut app = app_with(1);

        assert!(!app.handle_filter_input(FilterInput::Char('x')));
        assert_eq!(app.panel(PanelId::Left).filter(), "");
    }

    #[test]
    fn history_actions_move_the_active_panel_and_report_empty_history() {
        let mut app = app_with(1);
        app.panel_mut(PanelId::Left).visit_directory("/one");
        app.panel_mut(PanelId::Left).visit_directory("/two");

        app.handle_action(Action::HistoryBack);
        assert_eq!(
            app.panel(PanelId::Left).current_directory(),
            Some(std::path::Path::new("/one"))
        );
        assert_eq!(app.panel(PanelId::Right).current_directory(), None);
        assert!(app.notice().is_none());

        app.handle_action(Action::HistoryBack);
        assert!(
            app.notice().is_some_and(|text| text.contains("No older")),
            "notice: {:?}",
            app.notice()
        );

        app.handle_action(Action::HistoryForward);
        assert_eq!(
            app.panel(PanelId::Left).current_directory(),
            Some(std::path::Path::new("/two"))
        );

        app.handle_action(Action::HistoryForward);
        assert!(
            app.notice().is_some_and(|text| text.contains("No newer")),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn favorites_select_a_directory_for_the_active_panel_only() {
        let mut app = App::with_options(ShellOptions {
            favorites: vec![
                FavoriteDirectory {
                    name: "One".to_owned(),
                    path: PathBuf::from("/one"),
                },
                FavoriteDirectory {
                    name: "Two".to_owned(),
                    path: PathBuf::from("/two"),
                },
            ],
            ..ShellOptions::default()
        });
        app.set_viewport(viewport());

        app.handle_action(Action::ShowFavorites);
        assert!(app.favorites_open());
        assert_eq!(app.favorites_cursor(), 0);
        app.handle_action(Action::SwitchPanel);
        app.handle_action(Action::MoveDown);
        assert_eq!(app.active_panel(), PanelId::Left, "modal owns keys");
        assert_eq!(app.favorites_cursor(), 1);

        app.handle_action(Action::Open);

        assert!(!app.favorites_open());
        assert_eq!(
            app.panel(PanelId::Left).current_directory(),
            Some(std::path::Path::new("/two"))
        );
        assert_eq!(app.panel(PanelId::Right).current_directory(), None);
    }

    #[test]
    fn favorites_cancel_closes_the_overlay_without_quitting() {
        let mut app = App::with_options(ShellOptions {
            favorites: vec![FavoriteDirectory {
                name: "One".to_owned(),
                path: PathBuf::from("/one"),
            }],
            ..ShellOptions::default()
        });
        app.handle_action(Action::ShowFavorites);

        app.handle_action(Action::Cancel);

        assert!(!app.favorites_open());
        assert!(!app.is_quitting());
    }

    #[test]
    fn favorites_without_entries_explain_why_nothing_opened() {
        let mut app = App::new();

        app.handle_action(Action::ShowFavorites);

        assert!(!app.favorites_open());
        assert!(
            app.notice()
                .is_some_and(|text| text.contains("No favorite")),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn file_info_opens_for_the_selected_entry_and_closes_on_cancel() {
        let mut app = app_with(2);
        let entry = PanelEntry::new("report", EntryKind::Regular).with_size(42);
        app.panel_mut(PanelId::Left).visit_directory("/tmp");
        app.panel_mut(PanelId::Left).set_entries(vec![entry]);

        app.handle_action(Action::FileInfo);
        assert!(app.info_open());
        let info = app.file_info().expect("selected entry has info");
        assert_eq!(info.name, "report");
        assert_eq!(info.size, Some(42));
        assert_eq!(info.directory, Some(PathBuf::from("/tmp")));

        app.handle_action(Action::MoveDown);
        assert_eq!(app.panel(PanelId::Left).cursor(), 0, "modal owns keys");

        app.handle_action(Action::Cancel);
        assert!(!app.info_open());
        assert!(!app.is_quitting());
    }

    #[test]
    fn file_info_without_a_selected_entry_reports_a_notice() {
        let mut app = App::new();

        app.handle_action(Action::FileInfo);

        assert!(!app.info_open());
        assert!(
            app.notice()
                .is_some_and(|text| text.contains("No entry selected")),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn keyboard_help_opens_and_closes() {
        let mut app = App::new();
        app.handle_action(Action::KeyboardHelp);
        assert!(app.help_open());

        app.handle_help_input(crate::input::HelpInput::Cancel);
        assert!(!app.help_open());
    }

    #[test]
    fn palette_lists_actions_and_runs_the_selected_command() {
        let mut app = app_with(3);
        assert!(!app.handle_palette_input(PaletteInput::Char('x')));

        app.handle_action(Action::CommandPalette);
        assert!(app.palette_open());

        for character in "sort".chars() {
            assert!(app.handle_palette_input(PaletteInput::Char(character)));
        }
        let palette = app.palette().expect("palette open");
        assert_eq!(palette.query(), "sort");
        assert!(
            palette
                .selected()
                .is_some_and(|item| item.action() == Some(Action::CycleSort)),
            "selected: {:?}",
            palette.selected()
        );

        app.handle_palette_input(PaletteInput::Confirm);

        assert!(!app.palette_open());
        assert_eq!(app.panel(PanelId::Left).sort_key(), SortKey::Size);
    }

    #[test]
    fn palette_supports_backspace_navigation_and_cancel_without_quitting() {
        let mut app = app_with(2);
        app.handle_action(Action::CommandPalette);
        app.handle_palette_input(PaletteInput::Char('s'));
        app.handle_palette_input(PaletteInput::Char('x'));
        assert_eq!(app.palette().map(CommandPalette::query), Some("sx"));

        app.handle_palette_input(PaletteInput::Backspace);
        assert_eq!(app.palette().map(CommandPalette::query), Some("s"));

        app.handle_palette_input(PaletteInput::End);
        assert!(app.palette().and_then(CommandPalette::selected).is_some());
        app.handle_palette_input(PaletteInput::Home);
        assert_eq!(app.palette().map(CommandPalette::cursor), Some(0));

        app.handle_action(Action::MoveDown);
        assert_eq!(
            app.panel(PanelId::Left).cursor(),
            0,
            "palette swallows panel actions"
        );

        app.handle_palette_input(PaletteInput::Cancel);
        assert!(!app.palette_open());
        assert!(!app.is_quitting());
    }

    #[test]
    fn palette_with_no_matches_stays_open_until_cancelled() {
        let mut app = app_with(2);
        app.handle_action(Action::CommandPalette);
        for character in "zzzz".chars() {
            app.handle_palette_input(PaletteInput::Char(character));
        }
        assert!(
            app.palette()
                .is_some_and(|palette| palette.visible().is_empty())
        );

        app.handle_palette_input(PaletteInput::Confirm);
        assert!(app.palette_open());
        assert_eq!(app.panel(PanelId::Left).sort_key(), SortKey::Name);

        app.handle_palette_input(PaletteInput::Cancel);
        assert!(!app.palette_open());
    }

    #[test]
    fn right_click_opens_a_context_menu_for_the_clicked_entry() {
        let mut app = App::new();
        for id in PanelId::ALL {
            app.panel_mut(id).set_entries(
                (0..4)
                    .map(|index| PanelEntry::new(format!("file{index}"), EntryKind::Regular))
                    .collect(),
            );
        }
        app.set_viewport(viewport());

        app.handle_pointer(
            PointerEvent {
                column: 45,
                row: 3,
                kind: PointerKind::ContextMenu,
            },
            viewport(),
        );

        let menu = app.context_menu().expect("context menu opened");
        assert_eq!(app.active_panel(), PanelId::Right);
        assert_eq!(app.panel(PanelId::Right).cursor(), 2);
        assert!(
            menu.items()
                .iter()
                .any(|item| item.action() == Some(Action::Open)),
            "entry menu includes open"
        );
        assert_eq!(menu.anchor_column(), 45);
        assert_eq!(menu.anchor_row(), 3);

        app.handle_action(Action::MoveDown);
        app.handle_action(Action::Open);

        assert!(app.context_menu().is_none());
        assert!(app.panel(PanelId::Right).is_marked(Path::new("file2")));
    }

    #[test]
    fn context_menu_on_an_empty_panel_has_panel_actions_only() {
        let mut app = App::new();
        app.set_viewport(viewport());

        app.handle_pointer(
            PointerEvent {
                column: 5,
                row: 4,
                kind: PointerKind::ContextMenu,
            },
            viewport(),
        );

        let menu = app.context_menu().expect("context menu opened");
        assert_eq!(app.active_panel(), PanelId::Left);
        assert!(
            !menu
                .items()
                .iter()
                .any(|item| item.action() == Some(Action::Open)),
            "empty panel has no entry actions"
        );
        assert!(
            menu.items()
                .iter()
                .any(|item| item.action() == Some(Action::ToggleHidden))
        );

        app.handle_action(Action::Cancel);
        assert!(app.context_menu().is_none());
        assert!(!app.is_quitting());
    }

    #[test]
    fn context_menu_actions_are_modal_and_left_click_dismisses_it() {
        let mut app = app_with(3);
        app.handle_pointer(
            PointerEvent {
                column: 5,
                row: 2,
                kind: PointerKind::ContextMenu,
            },
            viewport(),
        );
        let open_before = app.context_menu().map(|menu| menu.cursor());

        app.handle_action(Action::SwitchPanel);
        assert_eq!(app.active_panel(), PanelId::Left);
        assert_eq!(app.context_menu().map(|menu| menu.cursor()), open_before);

        app.handle_pointer(
            PointerEvent {
                column: 5,
                row: 2,
                kind: PointerKind::Click,
            },
            viewport(),
        );
        assert!(app.context_menu().is_none());
        assert_eq!(app.panel(PanelId::Left).cursor(), 1);
    }

    #[test]
    fn right_click_on_the_status_line_closes_the_menu_without_opening_another() {
        let mut app = app_with(2);
        app.handle_pointer(
            PointerEvent {
                column: 5,
                row: 2,
                kind: PointerKind::ContextMenu,
            },
            viewport(),
        );
        assert!(app.context_menu().is_some());

        app.handle_pointer(
            PointerEvent {
                column: 5,
                row: 23,
                kind: PointerKind::ContextMenu,
            },
            viewport(),
        );

        assert!(app.context_menu().is_none());
    }

    #[test]
    fn pointer_events_are_ignored_while_the_palette_is_open() {
        let mut app = app_with(3);
        app.handle_action(Action::CommandPalette);

        app.handle_pointer(
            PointerEvent {
                column: 5,
                row: 2,
                kind: PointerKind::ContextMenu,
            },
            viewport(),
        );

        assert!(app.context_menu().is_none());
        assert_eq!(app.panel(PanelId::Left).cursor(), 0);
    }
    #[test]
    fn config_dialog_edits_a_working_copy_and_cancel_discards_changes() {
        let mut app = app_with(2);
        assert!(!app.handle_config_dialog_input(ConfigDialogInput::Up));

        app.handle_action(Action::ToggleHidden);
        app.handle_action(Action::ConfigDialog);
        assert!(app.config_dialog_open());
        let dialog = app.config_dialog().expect("dialog open");
        assert_eq!(dialog.cursor(), 0);
        assert_eq!(dialog.rows()[0].value, "yes", "shows live hidden state");
        assert!(dialog.working().general.show_hidden);

        assert!(app.handle_config_dialog_input(ConfigDialogInput::ChangeForward));
        assert_eq!(app.config_dialog().expect("dialog").rows()[0].value, "no");
        assert!(app.show_hidden(), "working copy is not applied yet");

        app.handle_config_dialog_input(ConfigDialogInput::Cancel);
        assert!(!app.config_dialog_open());
        assert!(!app.is_quitting());
        assert!(app.show_hidden(), "cancel keeps the previous setting");
        assert!(app.config().general.show_hidden);
    }

    #[test]
    fn config_dialog_navigates_and_edits_every_field() {
        let mut app = App::new();
        app.handle_action(Action::ConfigDialog);

        app.handle_config_dialog_input(ConfigDialogInput::Down);
        app.handle_config_dialog_input(ConfigDialogInput::ChangeForward);
        assert!(
            !app.config_dialog()
                .expect("dialog")
                .working()
                .general
                .confirm_delete
        );

        app.handle_config_dialog_input(ConfigDialogInput::Down);
        app.handle_config_dialog_input(ConfigDialogInput::ChangeBackward);
        assert_eq!(
            app.config_dialog()
                .expect("dialog")
                .working()
                .panels
                .sort_by,
            SortKey::Extension
        );
        app.handle_config_dialog_input(ConfigDialogInput::ChangeForward);
        assert_eq!(
            app.config_dialog()
                .expect("dialog")
                .working()
                .panels
                .sort_by,
            SortKey::Name
        );

        app.handle_config_dialog_input(ConfigDialogInput::Down);
        app.handle_config_dialog_input(ConfigDialogInput::ChangeForward);
        assert_eq!(
            app.config_dialog()
                .expect("dialog")
                .working()
                .panels
                .columns,
            vec![Column::Name, Column::Size]
        );

        app.handle_config_dialog_input(ConfigDialogInput::Down);
        app.handle_config_dialog_input(ConfigDialogInput::ChangeForward);
        assert_eq!(
            app.config_dialog()
                .expect("dialog")
                .working()
                .panels
                .columns,
            vec![Column::Name, Column::Size, Column::Date]
        );

        app.handle_config_dialog_input(ConfigDialogInput::End);
        assert_eq!(app.config_dialog().expect("dialog").cursor(), 5);
        app.handle_config_dialog_input(ConfigDialogInput::ChangeForward);
        assert_eq!(
            app.config_dialog()
                .expect("dialog")
                .working()
                .keybindings
                .profile,
            KeyProfile::Mc
        );

        app.handle_config_dialog_input(ConfigDialogInput::Home);
        assert_eq!(app.config_dialog().expect("dialog").cursor(), 0);
    }

    #[test]
    fn config_dialog_apply_updates_the_running_shell_and_favorites() {
        let mut config = Config::default();
        config.favorites.entries = vec![rcommander_config::Favorite {
            name: "tmp".to_owned(),
            path: "/tmp".to_owned(),
        }];
        let config = Config::from_toml_str(&config.to_toml_string().expect("serializes"))
            .expect("configuration is valid");
        let mut app = App::with_options(ShellOptions {
            config: config.clone(),
            keymap: config.keymap().expect("valid keymap"),
            ..ShellOptions::default()
        });
        app.panel_mut(PanelId::Left).set_entries(vec![
            PanelEntry::new(".hidden", EntryKind::Regular),
            PanelEntry::new("visible", EntryKind::Regular),
        ]);
        app.set_viewport(viewport());

        app.handle_action(Action::ConfigDialog);
        app.handle_config_dialog_input(ConfigDialogInput::ChangeForward);
        app.handle_config_dialog_input(ConfigDialogInput::Down);
        app.handle_config_dialog_input(ConfigDialogInput::ChangeForward);
        app.handle_config_dialog_input(ConfigDialogInput::Down);
        app.handle_config_dialog_input(ConfigDialogInput::ChangeForward);
        app.handle_config_dialog_input(ConfigDialogInput::Down);
        app.handle_config_dialog_input(ConfigDialogInput::ChangeForward);
        app.handle_config_dialog_input(ConfigDialogInput::Down);
        app.handle_config_dialog_input(ConfigDialogInput::ChangeForward);
        app.handle_config_dialog_input(ConfigDialogInput::End);
        app.handle_config_dialog_input(ConfigDialogInput::ChangeForward);
        app.handle_config_dialog_input(ConfigDialogInput::Confirm);

        assert!(!app.config_dialog_open());
        assert!(app.show_hidden());
        assert_eq!(app.columns(), &[Column::Name, Column::Size, Column::Date]);
        assert_eq!(app.panel(PanelId::Left).sort_key(), SortKey::Size);
        assert_eq!(app.panel(PanelId::Right).sort_key(), SortKey::Size);
        assert_eq!(app.panel(PanelId::Left).visible_entries(true).len(), 2);
        assert_eq!(
            app.favorites(),
            &[FavoriteDirectory {
                name: "tmp".to_owned(),
                path: PathBuf::from("/tmp"),
            }]
        );
        assert_eq!(app.config().keybindings.profile, KeyProfile::Mc);
        assert_eq!(
            app.config().panels.columns,
            vec![Column::Name, Column::Size, Column::Date]
        );
        assert!(!app.config().general.confirm_delete);
        assert!(
            app.notice()
                .is_some_and(|text| text.contains("config.toml unchanged")),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn transfer_concurrency_comes_from_validated_configuration() {
        let mut config = Config::default();
        config.transfers.concurrency = 4;
        let config = Config::from_toml_str(&config.to_toml_string().expect("serializes"))
            .expect("configuration is valid");
        let app = App::with_options(ShellOptions {
            config: config.clone(),
            keymap: config.keymap().expect("valid keymap"),
            ..ShellOptions::default()
        });
        assert_eq!(app.transfer_concurrency(), 4);

        let mut legacy = Config::default();
        legacy.transfers.concurrency = 0;
        let app = App::with_options(ShellOptions {
            config: legacy,
            ..ShellOptions::default()
        });
        assert_eq!(
            app.transfer_concurrency(),
            1,
            "queue always needs at least one usable slot"
        );
    }

    #[test]
    fn config_dialog_rejects_invalid_profile_change_in_place() {
        let mut config = Config::default();
        config.keybindings.profile = KeyProfile::Mc;
        config.keybindings.toggle_hidden = "F1".to_owned();
        let config = Config::from_toml_str(&config.to_toml_string().expect("serializes"))
            .expect("mc profile accepts F1");
        let mut app = App::with_options(ShellOptions {
            config: config.clone(),
            keymap: config.keymap().expect("valid keymap"),
            ..ShellOptions::default()
        });

        app.handle_action(Action::ConfigDialog);
        app.handle_config_dialog_input(ConfigDialogInput::End);
        app.handle_config_dialog_input(ConfigDialogInput::ChangeForward);

        let dialog = app.config_dialog().expect("dialog stays open");
        assert_eq!(dialog.working().keybindings.profile, KeyProfile::Mc);
        assert!(
            dialog
                .error()
                .is_some_and(|error| error.contains("keybindings.toggle_hidden")),
            "error: {:?}",
            dialog.error()
        );

        app.handle_config_dialog_input(ConfigDialogInput::Cancel);
        assert!(!app.config_dialog_open());
        assert_eq!(app.config().keybindings.profile, KeyProfile::Mc);
    }

    #[test]
    fn config_dialog_apply_failure_keeps_the_dialog_open_with_the_error() {
        let mut config = Config::default();
        config.keybindings.toggle_hidden = "Nonsense".to_owned();
        let mut app = App::with_options(ShellOptions {
            config,
            ..ShellOptions::default()
        });

        app.handle_action(Action::ConfigDialog);
        app.handle_config_dialog_input(ConfigDialogInput::Confirm);

        let dialog = app.config_dialog().expect("dialog stays open");
        assert!(
            dialog
                .error()
                .is_some_and(|error| error.contains("keybindings.toggle_hidden")),
            "error: {:?}",
            dialog.error()
        );
        assert!(!app.is_quitting());

        app.handle_config_dialog_input(ConfigDialogInput::Cancel);
        assert!(!app.config_dialog_open());
    }

    #[test]
    fn config_dialog_is_modal_for_actions_and_pointer_events() {
        let mut app = app_with(3);
        app.handle_action(Action::ConfigDialog);

        app.handle_action(Action::MoveDown);
        assert_eq!(
            app.panel(PanelId::Left).cursor(),
            0,
            "dialog owns navigation"
        );
        assert_eq!(app.config_dialog().expect("dialog").cursor(), 1);
        app.handle_action(Action::CommandPalette);
        assert!(!app.palette_open(), "dialog swallows palette shortcut");

        app.handle_pointer(
            PointerEvent {
                column: 5,
                row: 2,
                kind: PointerKind::ContextMenu,
            },
            viewport(),
        );
        assert!(app.context_menu().is_none());
        assert_eq!(app.panel(PanelId::Left).cursor(), 0);

        app.handle_action(Action::Cancel);
        assert!(!app.config_dialog_open());
        assert!(!app.is_quitting());
    }
    fn listing_entry(name: &str, kind: EntryKind, path: &str) -> PanelEntry {
        let mut entry = PanelEntry::new(name, kind);
        entry.path = PathBuf::from(path);
        entry.is_dir = kind == EntryKind::Directory;
        entry
    }

    #[test]
    fn starting_both_panels_requests_listings_for_the_same_directory() {
        let mut app = App::new();
        app.start_both(Path::new("/start"));

        assert_eq!(
            app.take_listing_requests(),
            vec![
                (PanelId::Left, PathBuf::from("/start")),
                (PanelId::Right, PathBuf::from("/start")),
            ]
        );

        app.apply_listing(
            PanelId::Left,
            Path::new("/start"),
            vec![listing_entry("file", EntryKind::Regular, "/start/file")],
        );

        assert_eq!(app.panel(PanelId::Left).visible_len(true), 1);
        assert!(app.take_listing_requests().is_empty());
    }

    #[test]
    fn enter_navigates_into_directories_and_requests_the_listing() {
        let mut app = App::new();
        app.start_both(Path::new("/base"));
        let _initial = app.take_listing_requests();
        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "sub",
            EntryKind::Directory,
            "/base/sub",
        )]);

        app.handle_action(Action::Open);

        assert_eq!(
            app.panel(PanelId::Left).current_directory(),
            Some(Path::new("/base/sub"))
        );
        assert_eq!(
            app.take_listing_requests(),
            vec![(PanelId::Left, PathBuf::from("/base/sub"))]
        );
    }

    #[test]
    fn enter_on_a_regular_file_requests_the_system_application() {
        let mut app = App::new();
        app.start_both(Path::new("/base"));
        let _initial = app.take_listing_requests();
        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "file.txt",
            EntryKind::Regular,
            "/base/file.txt",
        )]);

        app.handle_action(Action::Open);

        assert_eq!(
            app.take_open_request(),
            Some(OpenRequest {
                kind: OpenKind::System,
                path: PathBuf::from("/base/file.txt"),
                custom_action: None,
            })
        );
        assert!(app.notice().is_none());
        assert_eq!(
            app.panel(PanelId::Left).current_directory(),
            Some(Path::new("/base"))
        );
    }

    #[test]
    fn enter_on_an_executable_never_runs_it_automatically() {
        let mut app = App::new();
        app.start_both(Path::new("/base"));
        let _initial = app.take_listing_requests();
        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "script.sh",
            EntryKind::Executable,
            "/base/script.sh",
        )]);

        app.handle_action(Action::Open);

        assert!(app.take_open_request().is_none());
        assert!(
            app.notice()
                .is_some_and(|text| text.contains("not run automatically")),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn edit_action_requests_the_external_editor_for_a_file() {
        let mut app = App::new();
        app.start_both(Path::new("/base"));
        let _initial = app.take_listing_requests();
        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "notes.txt",
            EntryKind::Regular,
            "/base/notes.txt",
        )]);

        app.handle_action(Action::Edit);

        assert_eq!(
            app.take_open_request(),
            Some(OpenRequest {
                kind: OpenKind::Editor,
                path: PathBuf::from("/base/notes.txt"),
                custom_action: None,
            })
        );
    }

    #[test]
    fn run_action_requires_confirmation_before_requesting_execution() {
        let mut app = App::new();
        app.start_both(Path::new("/base"));
        let _initial = app.take_listing_requests();
        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "tool",
            EntryKind::Executable,
            "/base/tool",
        )]);

        app.handle_action(Action::Run);

        assert!(app.run_confirm_open());
        assert!(app.take_open_request().is_none());
        let dialog = app.run_confirm().expect("confirmation is open");
        assert!(dialog.message().contains("/base/tool"));

        app.handle_confirm_input(FilterInput::Confirm);

        assert!(!app.run_confirm_open());
        assert_eq!(
            app.take_open_request(),
            Some(OpenRequest {
                kind: OpenKind::Run,
                path: PathBuf::from("/base/tool"),
                custom_action: None,
            })
        );
    }

    #[test]
    fn run_confirmation_can_be_cancelled_without_executing() {
        let mut app = App::new();
        app.start_both(Path::new("/base"));
        let _initial = app.take_listing_requests();
        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "tool",
            EntryKind::Executable,
            "/base/tool",
        )]);

        app.handle_action(Action::Run);
        app.handle_confirm_input(FilterInput::Cancel);

        assert!(!app.run_confirm_open());
        assert!(app.take_open_request().is_none());
        assert!(
            app.notice().is_some_and(|text| text.contains("cancelled")),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn backspace_moves_to_the_parent_and_stops_at_the_root() {
        let mut app = App::new();
        app.start_both(Path::new("/tmp"));
        let _initial = app.take_listing_requests();

        app.handle_action(Action::ParentDirectory);
        assert_eq!(
            app.panel(PanelId::Left).current_directory(),
            Some(Path::new("/"))
        );

        let _root = app.take_listing_requests();
        app.handle_action(Action::ParentDirectory);
        assert!(
            app.notice().is_some_and(|text| text.contains("root")),
            "notice: {:?}",
            app.notice()
        );
        assert_eq!(
            app.panel(PanelId::Left).current_directory(),
            Some(Path::new("/"))
        );
    }

    #[test]
    fn stale_listings_do_not_replace_a_newer_directory() {
        let mut app = App::new();
        app.start_both(Path::new("/old"));
        let _initial = app.take_listing_requests();
        app.panel_mut(PanelId::Left).visit_directory("/new");
        let _new = app.take_listing_requests();

        app.apply_listing(
            PanelId::Left,
            Path::new("/old"),
            vec![listing_entry("stale", EntryKind::Regular, "/old/stale")],
        );

        assert!(app.panel(PanelId::Left).is_empty(true));
        assert_eq!(
            app.panel(PanelId::Left).current_directory(),
            Some(Path::new("/new"))
        );
    }

    #[test]
    fn listing_errors_name_the_directory_and_only_affect_the_current_one() {
        let mut app = App::new();
        app.start_both(Path::new("/missing"));
        let _initial = app.take_listing_requests();
        let error = CoreError::io(
            "/missing",
            std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        );

        app.set_listing_error(PanelId::Left, Path::new("/missing"), &error);
        let message = app.notice().unwrap_or_default().to_owned();
        assert!(
            message.contains("Cannot read /missing"),
            "notice: {message}"
        );

        app.set_listing_error(PanelId::Left, Path::new("/other"), &error);
        assert_eq!(app.notice(), Some(message.as_str()));
    }

    #[test]
    fn refreshing_requests_both_current_directories() {
        let mut app = App::new();
        app.start_both(Path::new("/work"));
        let _initial = app.take_listing_requests();

        app.refresh_panels();

        assert_eq!(
            app.take_listing_requests(),
            vec![
                (PanelId::Left, PathBuf::from("/work")),
                (PanelId::Right, PathBuf::from("/work")),
            ]
        );
    }
    #[test]
    fn mask_dialog_selects_visible_matching_entries() {
        let mut app = App::new();
        app.panel_mut(PanelId::Left).set_entries(vec![
            listing_entry("a.txt", EntryKind::Regular, "/dir/a.txt"),
            listing_entry("b.log", EntryKind::Regular, "/dir/b.log"),
            listing_entry(".hidden.txt", EntryKind::Regular, "/dir/.hidden.txt"),
        ]);

        app.handle_action(Action::SelectByMask);
        assert!(app.selection_dialog_open());
        for character in "*.TXT".chars() {
            app.handle_selection_input(FilterInput::Char(character));
        }
        app.handle_selection_input(FilterInput::Confirm);

        assert!(!app.selection_dialog_open());
        assert_eq!(app.panel(PanelId::Left).marked_count(), 1);
        assert!(app.panel(PanelId::Left).is_marked(Path::new("/dir/a.txt")));
        assert!(
            app.notice().is_some_and(|text| text.contains("Selected 1")),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn invalid_regex_keeps_the_dialog_open_and_selection_unchanged() {
        let mut app = App::new();
        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "a.txt",
            EntryKind::Regular,
            "/dir/a.txt",
        )]);

        app.handle_action(Action::SelectByRegex);
        app.handle_selection_input(FilterInput::Char('['));
        app.handle_selection_input(FilterInput::Confirm);

        assert!(app.selection_dialog_open());
        assert_eq!(app.panel(PanelId::Left).marked_count(), 0);
        assert!(
            app.selection_dialog()
                .and_then(SelectionDialog::error)
                .is_some_and(|error| error.starts_with("Invalid regex:")),
            "error: {:?}",
            app.selection_dialog().and_then(SelectionDialog::error)
        );
    }

    #[test]
    fn regex_selection_is_case_insensitive() {
        let mut app = App::new();
        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "Žlutá.txt",
            EntryKind::Regular,
            "/dir/žlutá.txt",
        )]);

        app.handle_action(Action::SelectByRegex);
        for character in "žlutá\\.TXT$".chars() {
            app.handle_selection_input(FilterInput::Char(character));
        }
        app.handle_selection_input(FilterInput::Confirm);

        assert_eq!(app.panel(PanelId::Left).marked_count(), 1);
        assert!(
            app.panel(PanelId::Left)
                .is_marked(Path::new("/dir/žlutá.txt"))
        );
    }

    #[test]
    fn selection_dialog_can_be_cancelled_without_changing_marks() {
        let mut app = App::new();
        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "a.txt",
            EntryKind::Regular,
            "/dir/a.txt",
        )]);

        app.handle_action(Action::SelectByMask);
        app.handle_selection_input(FilterInput::Char('*'));
        app.handle_selection_input(FilterInput::Cancel);

        assert!(!app.selection_dialog_open());
        assert_eq!(app.panel(PanelId::Left).marked_count(), 0);
    }

    #[test]
    fn invert_selection_toggles_visible_entries_and_reports_the_count() {
        let mut app = App::new();
        app.panel_mut(PanelId::Left).set_entries(vec![
            listing_entry("a", EntryKind::Regular, "/dir/a"),
            listing_entry("b", EntryKind::Regular, "/dir/b"),
            listing_entry(".hidden", EntryKind::Regular, "/dir/.hidden"),
        ]);

        app.handle_action(Action::InvertSelection);

        assert_eq!(app.panel(PanelId::Left).marked_count(), 2);
        assert!(
            app.notice()
                .is_some_and(|text| text.contains("2 visible entries")),
            "notice: {:?}",
            app.notice()
        );

        app.handle_action(Action::InvertSelection);
        assert_eq!(app.panel(PanelId::Left).marked_count(), 0);
    }

    #[test]
    fn selection_dialog_is_modal_for_actions_and_pointer_events() {
        let mut app = App::new();
        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "a.txt",
            EntryKind::Regular,
            "/dir/a.txt",
        )]);
        app.set_viewport(viewport());
        app.handle_action(Action::SelectByMask);

        app.handle_action(Action::MoveDown);
        app.handle_action(Action::Open);
        app.handle_pointer(
            PointerEvent {
                column: 5,
                row: 2,
                kind: PointerKind::ContextMenu,
            },
            viewport(),
        );

        assert!(app.selection_dialog_open());
        assert!(app.context_menu().is_none());
        assert_eq!(app.active_panel(), PanelId::Left);
        assert!(app.notice().is_none());
    }

    fn app_in_directory(directory: &str) -> App {
        let mut app = App::new();
        app.start_both(Path::new(directory));
        let _initial = app.take_listing_requests();
        app
    }

    #[test]
    fn git_status_is_only_applied_to_the_directory_that_is_still_active() {
        let mut app = app_in_directory("/work");
        app.apply_git_status(GitStatusOutcome {
            directory: PathBuf::from("/old"),
            state: GitStatusState::Changes,
        });
        assert_eq!(app.git_status(), None);

        app.apply_git_status(GitStatusOutcome {
            directory: PathBuf::from("/work"),
            state: GitStatusState::Clean,
        });
        assert_eq!(app.git_status(), Some(GitStatusState::Clean));

        app.set_active_panel(PanelId::Right);
        assert_eq!(app.git_status(), Some(GitStatusState::Clean));
        app.start_both(Path::new("/elsewhere"));
        let _requests = app.take_listing_requests();
        assert_eq!(app.git_status(), None);
    }

    fn type_text(app: &mut App, text: &str) {
        for character in text.chars() {
            app.handle_create_input(FilterInput::Char(character));
        }
    }

    #[test]
    fn create_file_dialog_submits_a_request_for_the_active_panel() {
        let mut app = app_in_directory("/dir");

        app.handle_action(Action::CreateFile);
        assert!(app.create_dialog_open());
        assert_eq!(
            app.create_dialog().map(CreateDialog::kind),
            Some(CreateKind::File)
        );

        type_text(&mut app, "notes.txt");
        app.handle_create_input(FilterInput::Confirm);

        let request = app.take_create_request().expect("creation request");
        assert_eq!(request.panel, PanelId::Left);
        assert_eq!(request.kind, CreateKind::File);
        assert_eq!(request.directory, PathBuf::from("/dir"));
        assert_eq!(request.name, OsString::from("notes.txt"));
        assert_eq!(request.target(), PathBuf::from("/dir/notes.txt"));
        assert!(
            app.create_dialog_open(),
            "dialog waits for the backend result"
        );
        assert!(app.take_create_request().is_none());
    }

    #[test]
    fn create_directory_uses_the_right_panel_and_directory() {
        let mut app = app_in_directory("/dir");
        app.switch_panel();

        app.handle_action(Action::CreateDirectory);
        type_text(&mut app, "new folder");
        app.handle_create_input(FilterInput::Confirm);

        let request = app.take_create_request().expect("creation request");
        assert_eq!(request.panel, PanelId::Right);
        assert_eq!(request.kind, CreateKind::Directory);
        assert_eq!(request.target(), PathBuf::from("/dir/new folder"));
    }

    #[test]
    fn invalid_create_names_keep_the_dialog_open_without_a_request() {
        let mut app = app_in_directory("/dir");
        app.handle_action(Action::CreateFile);

        type_text(&mut app, "sub/dir");
        app.handle_create_input(FilterInput::Confirm);

        assert!(app.create_dialog_open());
        assert!(app.take_create_request().is_none());
        assert!(
            app.create_dialog()
                .and_then(CreateDialog::error)
                .is_some_and(|error| error.starts_with("Invalid name:")),
            "error: {:?}",
            app.create_dialog().and_then(CreateDialog::error)
        );
    }

    #[test]
    fn empty_create_name_is_rejected_before_the_backend() {
        let mut app = app_in_directory("/dir");
        app.handle_action(Action::CreateDirectory);

        app.handle_create_input(FilterInput::Confirm);

        assert!(app.create_dialog_open());
        assert!(app.take_create_request().is_none());
        assert!(
            app.create_dialog()
                .and_then(CreateDialog::error)
                .is_some_and(|error| error.contains("empty")),
            "error: {:?}",
            app.create_dialog().and_then(CreateDialog::error)
        );
    }

    #[test]
    fn successful_creation_closes_the_dialog_and_focuses_the_new_entry() {
        let mut app = app_in_directory("/dir");
        app.handle_action(Action::CreateFile);
        type_text(&mut app, "new.txt");
        app.handle_create_input(FilterInput::Confirm);
        let request = app.take_create_request().expect("creation request");
        let created = PathBuf::from("/dir/new.txt");

        app.finish_create(&request, Ok(created.clone()));

        assert!(!app.create_dialog_open());
        assert!(
            app.notice()
                .is_some_and(|text| text.contains("Created file /dir/new.txt")),
            "notice: {:?}",
            app.notice()
        );
        assert_eq!(
            app.take_listing_requests(),
            vec![(PanelId::Left, PathBuf::from("/dir"))]
        );

        app.apply_listing(
            PanelId::Left,
            Path::new("/dir"),
            vec![
                listing_entry("a.txt", EntryKind::Regular, "/dir/a.txt"),
                listing_entry("new.txt", EntryKind::Regular, "/dir/new.txt"),
            ],
        );

        assert_eq!(
            app.panel(PanelId::Left)
                .current_entry(false)
                .map(|entry| entry.name.as_str()),
            Some("new.txt")
        );
    }

    #[test]
    fn an_existing_target_keeps_the_dialog_open_with_the_path() {
        let mut app = app_in_directory("/dir");
        app.handle_action(Action::CreateDirectory);
        type_text(&mut app, "taken");
        app.handle_create_input(FilterInput::Confirm);
        let request = app.take_create_request().expect("creation request");
        let error = CoreError::io(
            "/dir/taken",
            std::io::Error::from(std::io::ErrorKind::AlreadyExists),
        );

        app.finish_create(&request, Err(error));

        assert!(app.create_dialog_open());
        assert!(
            app.create_dialog()
                .and_then(CreateDialog::error)
                .is_some_and(
                    |error| error.contains("already exists") && error.contains("/dir/taken")
                ),
            "error: {:?}",
            app.create_dialog().and_then(CreateDialog::error)
        );
        assert!(app.take_listing_requests().is_empty());
    }

    #[test]
    fn permission_failure_names_the_target_and_keeps_the_dialog_open() {
        let mut app = app_in_directory("/dir");
        app.handle_action(Action::CreateFile);
        type_text(&mut app, "denied");
        app.handle_create_input(FilterInput::Confirm);
        let request = app.take_create_request().expect("creation request");
        let error = CoreError::io(
            "/dir/denied",
            std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        );

        app.finish_create(&request, Err(error));

        assert!(app.create_dialog_open());
        assert!(
            app.create_dialog()
                .and_then(CreateDialog::error)
                .is_some_and(
                    |error| error.contains("Cannot create file") && error.contains("/dir/denied")
                ),
            "error: {:?}",
            app.create_dialog().and_then(CreateDialog::error)
        );
    }

    #[test]
    fn cancelling_creation_closes_the_dialog_without_a_request() {
        let mut app = app_in_directory("/dir");
        app.handle_action(Action::CreateFile);
        type_text(&mut app, "ab");

        app.handle_create_input(FilterInput::Cancel);

        assert!(!app.create_dialog_open());
        assert!(app.take_create_request().is_none());
        assert!(app.notice().is_none());
    }

    #[test]
    fn create_dialog_is_modal_for_actions_and_pointer_events() {
        let mut app = app_with(2);
        app.set_viewport(viewport());
        app.handle_action(Action::CreateFile);

        app.handle_action(Action::MoveDown);
        app.handle_action(Action::Open);
        app.handle_pointer(
            PointerEvent {
                column: 5,
                row: 2,
                kind: PointerKind::ContextMenu,
            },
            viewport(),
        );

        assert!(app.create_dialog_open());
        assert!(app.context_menu().is_none());
        assert_eq!(app.panel(PanelId::Left).cursor(), 0);
        assert!(app.notice().is_none());

        app.handle_action(Action::Cancel);
        assert!(!app.create_dialog_open());
        assert!(!app.is_quitting());
    }

    fn app_with_selected_file(directory: &str, name: &str) -> App {
        let mut app = app_in_directory(directory);
        let path = Path::new(directory).join(name);
        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            name,
            EntryKind::Regular,
            path.to_str().expect("utf8"),
        )]);
        app
    }

    fn type_into_rename(app: &mut App, text: &str) {
        for character in text.chars() {
            app.handle_rename_input(FilterInput::Char(character));
        }
    }

    fn type_into_copy(app: &mut App, text: &str) {
        for character in text.chars() {
            app.handle_copy_input(FilterInput::Char(character));
        }
    }

    #[test]
    fn rename_submits_a_request_for_the_selected_entry() {
        let mut app = app_with_selected_file("/dir", "old.txt");

        app.handle_action(Action::Rename);
        assert!(app.rename_dialog_open());
        let dialog = app.rename_dialog().expect("rename dialog");
        assert_eq!(dialog.source(), Path::new("/dir/old.txt"));
        assert_eq!(dialog.original_name(), "old.txt");

        type_into_rename(&mut app, "new.txt");
        app.handle_rename_input(FilterInput::Confirm);

        let request = app.take_rename_request().expect("rename request");
        assert_eq!(request.panel, PanelId::Left);
        assert_eq!(request.source, PathBuf::from("/dir/old.txt"));
        assert_eq!(request.new_name, OsString::from("new.txt"));
        assert_eq!(request.target(), PathBuf::from("/dir/new.txt"));
        assert!(!request.replace);
        assert!(app.rename_dialog_open(), "dialog waits for the backend");
        assert!(app.take_rename_request().is_none());
    }

    #[test]
    fn invalid_rename_names_keep_the_dialog_open_without_a_request() {
        let mut app = app_with_selected_file("/dir", "old.txt");
        app.handle_action(Action::Rename);

        type_into_rename(&mut app, "sub/new.txt");
        app.handle_rename_input(FilterInput::Confirm);

        assert!(app.rename_dialog_open());
        assert!(app.take_rename_request().is_none());
        assert!(
            app.rename_dialog()
                .and_then(RenameDialog::error)
                .is_some_and(|error| error.starts_with("Invalid name:")),
            "error: {:?}",
            app.rename_dialog().and_then(RenameDialog::error)
        );
    }

    #[test]
    fn rename_collision_requires_confirmation_and_rejection_changes_nothing() {
        let mut app = app_with_selected_file("/dir", "old.txt");
        app.handle_action(Action::Rename);
        type_into_rename(&mut app, "taken.txt");
        app.handle_rename_input(FilterInput::Confirm);
        let request = app.take_rename_request().expect("rename request");
        let error = CoreError::io(
            "/dir/taken.txt",
            std::io::Error::from(std::io::ErrorKind::AlreadyExists),
        );

        app.finish_rename(&request, Err(error));

        assert!(app.rename_confirm_open());
        assert!(app.rename_dialog_open());
        let confirm = app.rename_confirm().expect("confirmation");
        assert!(confirm.message().contains("/dir/taken.txt"));
        assert!(confirm.message().contains("/dir/old.txt"));
        assert!(app.notice().is_none());
        assert!(app.take_listing_requests().is_empty());

        app.handle_confirm_input(FilterInput::Cancel);

        assert!(!app.rename_confirm_open());
        assert!(app.rename_dialog_open());
        assert!(
            app.rename_dialog()
                .and_then(RenameDialog::error)
                .is_some_and(|error| error.contains("nothing was changed")),
            "error: {:?}",
            app.rename_dialog().and_then(RenameDialog::error)
        );
        assert!(app.take_rename_request().is_none());
        assert!(app.take_listing_requests().is_empty());
    }

    #[test]
    fn confirmed_rename_replaces_the_target_and_focuses_the_result() {
        let mut app = app_with_selected_file("/dir", "old.txt");
        app.handle_action(Action::Rename);
        type_into_rename(&mut app, "taken.txt");
        app.handle_rename_input(FilterInput::Confirm);
        let request = app.take_rename_request().expect("rename request");
        let error = CoreError::io(
            "/dir/taken.txt",
            std::io::Error::from(std::io::ErrorKind::AlreadyExists),
        );
        app.finish_rename(&request, Err(error));

        app.handle_confirm_input(FilterInput::Confirm);

        assert!(!app.rename_confirm_open());
        let replacement = app.take_rename_request().expect("confirmed request");
        assert!(replacement.replace, "only confirmation sets replace");
        let target = PathBuf::from("/dir/taken.txt");
        app.finish_rename(&replacement, Ok(target.clone()));

        // Record in journal for undo
        app.journal.record(
            rcommander_core::journal::UndoType::Rename,
            target,
            Some("old.txt".to_owned()),
        );

        assert!(!app.rename_dialog_open());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Renamed to /dir/taken.txt")),
            "notice: {:?}",
            app.notice()
        );
        assert_eq!(
            app.take_listing_requests(),
            vec![(PanelId::Left, PathBuf::from("/dir"))]
        );
        app.apply_listing(
            PanelId::Left,
            Path::new("/dir"),
            vec![listing_entry(
                "taken.txt",
                EntryKind::Regular,
                "/dir/taken.txt",
            )],
        );
        assert_eq!(
            app.panel(PanelId::Left)
                .current_entry(false)
                .map(|entry| entry.name.as_str()),
            Some("taken.txt")
        );
    }

    #[test]
    fn rename_permission_failure_keeps_the_dialog_open_with_the_path() {
        let mut app = app_with_selected_file("/dir", "old.txt");
        app.handle_action(Action::Rename);
        type_into_rename(&mut app, "denied.txt");
        app.handle_rename_input(FilterInput::Confirm);
        let request = app.take_rename_request().expect("rename request");
        let error = CoreError::io(
            "/dir/denied.txt",
            std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        );

        app.finish_rename(&request, Err(error));

        assert!(app.rename_dialog_open());
        assert!(!app.rename_confirm_open());
        assert!(
            app.rename_dialog()
                .and_then(RenameDialog::error)
                .is_some_and(|error| {
                    error.contains("Cannot rename to") && error.contains("/dir/denied.txt")
                }),
            "error: {:?}",
            app.rename_dialog().and_then(RenameDialog::error)
        );
        assert!(app.notice().is_none());
    }

    #[test]
    fn copy_submits_a_request_for_the_active_right_panel() {
        let mut app = app_in_directory("/dir");
        app.switch_panel();
        app.panel_mut(PanelId::Right)
            .set_entries(vec![listing_entry(
                "orig.txt",
                EntryKind::Regular,
                "/dir/orig.txt",
            )]);

        app.handle_action(Action::Copy);
        assert!(app.copy_dialog_open());
        let dialog = app.copy_dialog().expect("copy dialog");
        assert_eq!(dialog.source(), Path::new("/dir/orig.txt"));
        assert_eq!(dialog.original_name(), "orig.txt");

        type_into_copy(&mut app, "copy.txt");
        app.handle_copy_input(FilterInput::Confirm);

        let request = app.take_copy_request().expect("copy request");
        assert_eq!(request.panel, PanelId::Right);
        assert_eq!(request.source, PathBuf::from("/dir/orig.txt"));
        assert_eq!(request.new_name, OsString::from("copy.txt"));
        assert_eq!(request.target(), PathBuf::from("/dir/copy.txt"));
        assert!(!request.replace);
        assert!(app.copy_dialog_open(), "dialog waits for the backend");
        assert!(app.take_copy_request().is_none());
    }

    #[test]
    fn invalid_copy_names_keep_the_dialog_open_without_a_request() {
        let mut app = app_with_selected_file("/dir", "orig.txt");
        app.handle_action(Action::Copy);

        type_into_copy(&mut app, "sub/copy.txt");
        app.handle_copy_input(FilterInput::Confirm);

        assert!(app.copy_dialog_open());
        assert!(app.take_copy_request().is_none());
        assert!(
            app.copy_dialog()
                .and_then(CopyDialog::error)
                .is_some_and(|error| error.starts_with("Invalid name:")),
            "error: {:?}",
            app.copy_dialog().and_then(CopyDialog::error)
        );
    }

    #[test]
    fn copy_collision_requires_confirmation_and_rejection_changes_nothing() {
        let mut app = app_with_selected_file("/dir", "orig.txt");
        app.handle_action(Action::Copy);
        type_into_copy(&mut app, "taken.txt");
        app.handle_copy_input(FilterInput::Confirm);
        let request = app.take_copy_request().expect("copy request");
        let error = CoreError::io(
            "/dir/taken.txt",
            std::io::Error::from(std::io::ErrorKind::AlreadyExists),
        );

        app.finish_copy(&request, Err(error));

        assert!(app.copy_confirm_open());
        assert!(app.copy_dialog_open());
        let confirm = app.copy_confirm().expect("confirmation");
        assert!(confirm.message().contains("/dir/taken.txt"));
        assert!(confirm.message().contains("/dir/orig.txt"));
        assert!(app.notice().is_none());
        assert!(app.take_listing_requests().is_empty());

        app.handle_confirm_input(FilterInput::Cancel);

        assert!(!app.copy_confirm_open());
        assert!(app.copy_dialog_open());
        assert!(
            app.copy_dialog()
                .and_then(CopyDialog::error)
                .is_some_and(|error| error.contains("nothing was changed")),
            "error: {:?}",
            app.copy_dialog().and_then(CopyDialog::error)
        );
        assert!(app.take_copy_request().is_none());
        assert!(app.take_listing_requests().is_empty());
    }

    #[test]
    fn confirmed_copy_replaces_the_target_and_focuses_the_result() {
        let mut app = app_with_selected_file("/dir", "orig.txt");
        app.handle_action(Action::Copy);
        type_into_copy(&mut app, "taken.txt");
        app.handle_copy_input(FilterInput::Confirm);
        let request = app.take_copy_request().expect("copy request");
        let error = CoreError::io(
            "/dir/taken.txt",
            std::io::Error::from(std::io::ErrorKind::AlreadyExists),
        );
        app.finish_copy(&request, Err(error));

        app.handle_confirm_input(FilterInput::Confirm);

        assert!(!app.copy_confirm_open());
        let replacement = app.take_copy_request().expect("confirmed request");
        assert!(replacement.replace, "only confirmation sets replace");
        let target = PathBuf::from("/dir/taken.txt");
        app.finish_copy(&replacement, Ok(target.clone()));

        // Record in journal for undo
        app.journal
            .record(rcommander_core::journal::UndoType::Copy, target, None);

        assert!(!app.copy_dialog_open());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Copied to /dir/taken.txt")),
            "notice: {:?}",
            app.notice()
        );
        assert_eq!(
            app.take_listing_requests(),
            vec![(PanelId::Left, PathBuf::from("/dir"))]
        );
        app.apply_listing(
            PanelId::Left,
            Path::new("/dir"),
            vec![
                listing_entry("orig.txt", EntryKind::Regular, "/dir/orig.txt"),
                listing_entry("taken.txt", EntryKind::Regular, "/dir/taken.txt"),
            ],
        );
        assert_eq!(
            app.panel(PanelId::Left)
                .current_entry(false)
                .map(|entry| entry.name.as_str()),
            Some("taken.txt")
        );
    }

    #[test]
    fn copy_permission_failure_keeps_the_dialog_open_with_the_path() {
        let mut app = app_with_selected_file("/dir", "orig.txt");
        app.handle_action(Action::Copy);
        type_into_copy(&mut app, "denied.txt");
        app.handle_copy_input(FilterInput::Confirm);
        let request = app.take_copy_request().expect("copy request");
        let error = CoreError::io(
            "/dir/denied.txt",
            std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        );

        app.finish_copy(&request, Err(error));

        assert!(app.copy_dialog_open());
        assert!(!app.copy_confirm_open());
        assert!(
            app.copy_dialog()
                .and_then(CopyDialog::error)
                .is_some_and(|error| {
                    error.contains("Cannot copy to") && error.contains("/dir/denied.txt")
                }),
            "error: {:?}",
            app.copy_dialog().and_then(CopyDialog::error)
        );
        assert!(app.notice().is_none());
    }

    #[test]
    fn copy_dialog_and_confirmation_are_modal_for_actions_and_pointer() {
        let mut app = app_with_selected_file("/dir", "orig.txt");
        app.set_viewport(viewport());
        app.handle_action(Action::Copy);

        app.handle_action(Action::MoveDown);
        app.handle_action(Action::Open);
        app.handle_pointer(
            PointerEvent {
                column: 5,
                row: 2,
                kind: PointerKind::ContextMenu,
            },
            viewport(),
        );
        assert!(app.copy_dialog_open());
        assert!(app.context_menu().is_none());
        assert_eq!(app.panel(PanelId::Left).cursor(), 0);

        type_into_copy(&mut app, "taken.txt");
        app.handle_copy_input(FilterInput::Confirm);
        let request = app.take_copy_request().expect("copy request");
        let error = CoreError::io(
            "/dir/taken.txt",
            std::io::Error::from(std::io::ErrorKind::AlreadyExists),
        );
        app.finish_copy(&request, Err(error));
        assert!(app.copy_confirm_open());

        app.handle_action(Action::MoveDown);
        app.handle_action(Action::Cancel);
        assert!(
            !app.copy_confirm_open(),
            "Cancel closes only the confirmation"
        );
        assert!(app.copy_dialog_open());
        assert!(!app.is_quitting());

        app.handle_action(Action::Cancel);
        assert!(!app.copy_dialog_open());
        assert!(!app.is_quitting());
    }

    fn app_for_move(source_dir: &str, destination_dir: &str, name: &str) -> App {
        let mut app = App::new();
        app.start_both(Path::new(source_dir));
        let _ = app.take_listing_requests();
        app.panel_mut(PanelId::Right)
            .visit_directory(Path::new(destination_dir));
        let _ = app.take_listing_requests();
        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            name,
            EntryKind::Regular,
            &format!("{source_dir}/{name}"),
        )]);
        app
    }

    #[test]
    fn move_submits_a_request_to_the_other_panel_directory() {
        let mut app = app_for_move("/from", "/to", "item.txt");

        app.handle_action(Action::Move);

        let request = app.take_move_request().expect("move request");
        assert_eq!(request.source_panel, PanelId::Left);
        assert_eq!(request.destination_panel, PanelId::Right);
        assert_eq!(request.source, PathBuf::from("/from/item.txt"));
        assert_eq!(request.destination, PathBuf::from("/to"));
        assert_eq!(request.name, OsString::from("item.txt"));
        assert_eq!(request.target(), PathBuf::from("/to/item.txt"));
        assert!(!request.replace);
        assert!(app.notice().is_none());
        assert!(app.take_move_request().is_none());
    }

    #[test]
    fn move_from_the_right_panel_targets_the_left_panel() {
        let mut app = app_for_move("/from", "/to", "item.txt");
        app.switch_panel();
        app.panel_mut(PanelId::Right)
            .set_entries(vec![listing_entry(
                "right.txt",
                EntryKind::Regular,
                "/to/right.txt",
            )]);

        app.handle_action(Action::Move);

        let request = app.take_move_request().expect("move request");
        assert_eq!(request.source_panel, PanelId::Right);
        assert_eq!(request.destination_panel, PanelId::Left);
        assert_eq!(request.source, PathBuf::from("/to/right.txt"));
        assert_eq!(request.destination, PathBuf::from("/from"));
        assert_eq!(request.target(), PathBuf::from("/from/right.txt"));
    }

    #[test]
    fn move_without_an_entry_or_destination_explains_why_nothing_started() {
        let mut empty = App::new();
        empty.handle_action(Action::Move);
        assert!(
            empty
                .notice()
                .is_some_and(|notice| notice.contains("no entry to move")),
            "notice: {:?}",
            empty.notice()
        );
        assert!(empty.take_move_request().is_none());

        let mut app = App::new();
        app.panel_mut(PanelId::Left)
            .visit_directory(Path::new("/from"));
        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "item.txt",
            EntryKind::Regular,
            "/from/item.txt",
        )]);
        app.handle_action(Action::Move);
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("other panel has no directory")),
            "notice: {:?}",
            app.notice()
        );
        assert!(app.take_move_request().is_none());
    }

    #[test]
    fn move_refuses_the_same_path_and_directory_into_itself_before_a_request() {
        let mut same = App::new();
        same.start_both(Path::new("/same"));
        let _ = same.take_listing_requests();
        same.panel_mut(PanelId::Left)
            .set_entries(vec![listing_entry(
                "item.txt",
                EntryKind::Regular,
                "/same/item.txt",
            )]);
        same.handle_action(Action::Move);
        assert!(
            same.notice()
                .is_some_and(|notice| notice.contains("same") && notice.contains("nothing")),
            "notice: {:?}",
            same.notice()
        );
        assert!(same.take_move_request().is_none());

        let mut nested = app_for_move("/tree", "/tree/sub", "tree");
        nested
            .panel_mut(PanelId::Left)
            .set_entries(vec![listing_entry("tree", EntryKind::Directory, "/tree")]);
        nested.handle_action(Action::Move);
        assert!(
            nested
                .notice()
                .is_some_and(|notice| notice.contains("directory into itself")),
            "notice: {:?}",
            nested.notice()
        );
        assert!(nested.take_move_request().is_none());
    }

    #[test]
    fn move_collision_requires_confirmation_and_rejection_changes_nothing() {
        let mut app = app_for_move("/from", "/to", "item.txt");
        app.handle_action(Action::Move);
        let request = app.take_move_request().expect("move request");
        let error = CoreError::io(
            "/to/item.txt",
            std::io::Error::from(std::io::ErrorKind::AlreadyExists),
        );

        app.finish_move(&request, Err(error));

        assert!(app.move_confirm_open());
        let confirm = app.move_confirm().expect("confirmation");
        assert!(confirm.message().contains("/to/item.txt"));
        assert!(confirm.message().contains("/from/item.txt"));
        assert!(app.notice().is_none());
        assert!(app.take_listing_requests().is_empty());

        app.handle_confirm_input(FilterInput::Cancel);

        assert!(!app.move_confirm_open());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Move cancelled")
                    && notice.contains("nothing was changed")),
            "notice: {:?}",
            app.notice()
        );
        assert!(app.take_move_request().is_none());
        assert!(app.take_listing_requests().is_empty());
    }

    #[test]
    fn confirmed_move_replaces_the_target_and_refreshes_both_panels() {
        let mut app = app_for_move("/from", "/to", "item.txt");
        app.handle_action(Action::Move);
        let request = app.take_move_request().expect("move request");
        let error = CoreError::io(
            "/to/item.txt",
            std::io::Error::from(std::io::ErrorKind::AlreadyExists),
        );
        app.finish_move(&request, Err(error));

        app.handle_confirm_input(FilterInput::Confirm);

        assert!(!app.move_confirm_open());
        let replacement = app.take_move_request().expect("confirmed request");
        assert!(replacement.replace, "only confirmation sets replace");
        let target = PathBuf::from("/to/item.txt");
        app.finish_move(&replacement, Ok(target.clone()));

        assert!(!app.move_confirm_open());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Moved to /to/item.txt")),
            "notice: {:?}",
            app.notice()
        );
        assert_eq!(
            app.take_listing_requests(),
            vec![
                (PanelId::Left, PathBuf::from("/from")),
                (PanelId::Right, PathBuf::from("/to")),
            ]
        );
        app.apply_listing(
            PanelId::Right,
            Path::new("/to"),
            vec![listing_entry(
                "item.txt",
                EntryKind::Regular,
                "/to/item.txt",
            )],
        );
        assert_eq!(
            app.panel(PanelId::Right)
                .current_entry(false)
                .map(|entry| entry.name.as_str()),
            Some("item.txt")
        );
    }

    #[test]
    fn move_failure_reports_the_exact_target_without_refreshing() {
        let mut app = app_for_move("/from", "/to", "item.txt");
        app.handle_action(Action::Move);
        let request = app.take_move_request().expect("move request");
        let error = CoreError::io(
            "/to/item.txt",
            std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        );

        app.finish_move(&request, Err(error));

        assert!(!app.move_confirm_open());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Cannot move to /to/item.txt")),
            "notice: {:?}",
            app.notice()
        );
        assert!(app.take_listing_requests().is_empty());
    }

    #[test]
    fn move_refusal_is_reported_without_a_confirmation() {
        let mut app = app_for_move("/tree", "/alias/sub", "tree");
        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "tree",
            EntryKind::Directory,
            "/tree",
        )]);
        app.handle_action(Action::Move);
        let request = app.take_move_request().expect("move request");
        let error = CoreError::Refused {
            reason: "cannot move a directory into itself".to_owned(),
        };

        app.finish_move(&request, Err(error));

        assert!(!app.move_confirm_open());
        assert!(
            app.notice().is_some_and(|notice| {
                notice.contains("Move refused")
                    && notice.contains("cannot move a directory into itself")
            }),
            "notice: {:?}",
            app.notice()
        );
        assert!(app.take_listing_requests().is_empty());
    }

    #[test]
    fn move_confirmation_is_modal_for_actions_and_pointer() {
        let mut app = app_for_move("/from", "/to", "item.txt");
        app.set_viewport(viewport());
        app.handle_action(Action::Move);
        let request = app.take_move_request().expect("move request");
        let error = CoreError::io(
            "/to/item.txt",
            std::io::Error::from(std::io::ErrorKind::AlreadyExists),
        );
        app.finish_move(&request, Err(error));
        assert!(app.move_confirm_open());

        app.handle_action(Action::MoveDown);
        app.handle_action(Action::Open);
        app.handle_action(Action::Move);
        app.handle_pointer(
            PointerEvent {
                column: 5,
                row: 2,
                kind: PointerKind::ContextMenu,
            },
            viewport(),
        );
        assert!(app.move_confirm_open());
        assert!(app.context_menu().is_none());
        assert_eq!(app.panel(PanelId::Left).cursor(), 0);
        assert!(app.take_move_request().is_none());

        app.handle_action(Action::Cancel);
        assert!(!app.move_confirm_open());
        assert!(!app.is_quitting());
    }

    #[test]
    fn delete_dialog_submits_a_request_for_the_current_file() {
        let mut app = app_with_selected_file("/dir", "gone.txt");

        app.handle_action(Action::Delete);

        assert!(app.delete_dialog_open());
        let dialog = app.delete_dialog().expect("delete dialog");
        assert_eq!(dialog.count(), 1);
        assert!(!dialog.recursive());
        assert_eq!(dialog.targets()[0].path, PathBuf::from("/dir/gone.txt"));
        assert!(!dialog.targets()[0].recursive);
        assert_eq!(dialog.title(), "Permanently delete 1 item?");

        app.handle_delete_input(FilterInput::Confirm);

        let request = app.take_delete_request().expect("delete request");
        assert_eq!(request.panel, PanelId::Left);
        assert_eq!(request.count(), 1);
        assert_eq!(request.targets[0].path, PathBuf::from("/dir/gone.txt"));
        assert!(!request.targets[0].recursive);
        assert!(app.delete_dialog_open(), "dialog waits for the backend");
        assert!(app.take_delete_request().is_none());
    }

    #[test]
    fn delete_dialog_marks_directories_as_recursive() {
        let mut app = App::new();
        app.start_both(Path::new("/dir"));
        let _ = app.take_listing_requests();
        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "tree",
            EntryKind::Directory,
            "/dir/tree",
        )]);

        app.handle_action(Action::Delete);

        let dialog = app.delete_dialog().expect("delete dialog");
        assert!(dialog.recursive());
        assert!(dialog.targets()[0].recursive);
        app.handle_delete_input(FilterInput::Confirm);
        let request = app.take_delete_request().expect("delete request");
        assert!(request.targets[0].recursive);
    }

    #[test]
    fn marked_entries_are_deleted_instead_of_the_current_entry() {
        let mut app = app_in_directory("/dir");
        app.panel_mut(PanelId::Left).set_entries(vec![
            listing_entry("a.txt", EntryKind::Regular, "/dir/a.txt"),
            listing_entry("b.txt", EntryKind::Regular, "/dir/b.txt"),
            listing_entry("c.txt", EntryKind::Regular, "/dir/c.txt"),
        ]);
        app.panel_mut(PanelId::Left).set_cursor(0, false);
        app.panel_mut(PanelId::Left).toggle_mark(false);
        app.panel_mut(PanelId::Left).set_cursor(2, false);
        app.panel_mut(PanelId::Left).toggle_mark(false);
        app.panel_mut(PanelId::Left).set_cursor(1, false);

        app.handle_action(Action::Delete);

        let dialog = app.delete_dialog().expect("delete dialog");
        assert_eq!(dialog.count(), 2);
        let paths: Vec<PathBuf> = dialog
            .targets()
            .iter()
            .map(|target| target.path.clone())
            .collect();
        assert_eq!(
            paths,
            vec![PathBuf::from("/dir/a.txt"), PathBuf::from("/dir/c.txt")],
            "only marked paths are deleted, sorted by exact path"
        );
        assert!(
            paths.iter().all(|path| path != Path::new("/dir/b.txt")),
            "the unmarked current entry must stay"
        );

        app.handle_delete_input(FilterInput::Confirm);
        let request = app.take_delete_request().expect("delete request");
        assert_eq!(request.count(), 2);
    }

    #[test]
    fn empty_panel_delete_reports_nothing_to_delete() {
        let mut app = App::new();

        app.handle_action(Action::Delete);

        assert!(!app.delete_dialog_open());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("no entry to delete")),
            "notice: {:?}",
            app.notice()
        );
        assert!(!app.handle_delete_input(FilterInput::Confirm));
        assert!(app.take_delete_request().is_none());
        assert!(app.take_listing_requests().is_empty());
    }

    #[test]
    fn delete_cancel_leaves_nothing_pending_and_changes_nothing() {
        let mut app = app_with_selected_file("/dir", "keep.txt");

        app.handle_action(Action::Delete);
        assert!(app.delete_dialog_open());
        assert!(app.handle_delete_input(FilterInput::Cancel));

        assert!(!app.delete_dialog_open());
        assert!(app.take_delete_request().is_none());
        assert!(app.take_listing_requests().is_empty());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("nothing was deleted")),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn delete_success_reports_the_path_and_reloads_the_panel() {
        let mut app = app_with_selected_file("/dir", "gone.txt");
        app.handle_action(Action::Delete);
        app.handle_delete_input(FilterInput::Confirm);
        let request = app.take_delete_request().expect("delete request");

        app.finish_delete(&request, Ok(1));

        assert!(!app.delete_dialog_open());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Permanently deleted /dir/gone.txt")),
            "notice: {:?}",
            app.notice()
        );
        assert_eq!(
            app.take_listing_requests(),
            vec![(PanelId::Left, PathBuf::from("/dir"))]
        );
    }

    #[test]
    fn delete_batch_success_reports_the_count() {
        let mut app = app_in_directory("/dir");
        app.panel_mut(PanelId::Left).set_entries(vec![
            listing_entry("a.txt", EntryKind::Regular, "/dir/a.txt"),
            listing_entry("b.txt", EntryKind::Regular, "/dir/b.txt"),
        ]);
        app.panel_mut(PanelId::Left).toggle_mark(false);
        app.panel_mut(PanelId::Left).set_cursor(1, false);
        app.panel_mut(PanelId::Left).toggle_mark(false);
        app.handle_action(Action::Delete);
        app.handle_delete_input(FilterInput::Confirm);
        let request = app.take_delete_request().expect("delete request");

        app.finish_delete(&request, Ok(2));

        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Permanently deleted 2 items")),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn delete_failure_reports_the_exact_path_and_reloads() {
        let mut app = app_with_selected_file("/dir", "gone.txt");
        app.handle_action(Action::Delete);
        app.handle_delete_input(FilterInput::Confirm);
        let request = app.take_delete_request().expect("delete request");
        let error = CoreError::io(
            "/dir/gone.txt",
            std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        );

        app.finish_delete(&request, Err(error));

        assert!(!app.delete_dialog_open());
        assert!(
            app.notice().is_some_and(|notice| {
                notice.contains("Deletion stopped")
                    && notice.contains("/dir/gone.txt")
                    && notice.contains("Remaining entries were not deleted")
            }),
            "notice: {:?}",
            app.notice()
        );
        assert_eq!(
            app.take_listing_requests(),
            vec![(PanelId::Left, PathBuf::from("/dir"))],
            "a partial batch must refresh the panel to show what remains"
        );
    }

    #[test]
    fn delete_dialog_is_always_shown_even_when_confirm_delete_is_false() {
        let mut app = app_with_selected_file("/dir", "gone.txt");
        app.config.general.confirm_delete = false;

        app.handle_action(Action::Delete);

        assert!(
            app.delete_dialog_open(),
            "permanent deletion must always ask for confirmation"
        );
        assert!(app.take_delete_request().is_none());
    }

    #[test]
    fn delete_dialog_is_modal_for_actions_and_pointer() {
        let mut app = app_with_selected_file("/dir", "gone.txt");
        app.set_viewport(viewport());
        app.handle_action(Action::Delete);

        app.handle_action(Action::MoveDown);
        app.handle_action(Action::Open);
        app.handle_action(Action::Delete);
        app.handle_pointer(
            PointerEvent {
                column: 5,
                row: 2,
                kind: PointerKind::ContextMenu,
            },
            viewport(),
        );
        assert!(app.delete_dialog_open());
        assert!(app.context_menu().is_none());
        assert_eq!(app.panel(PanelId::Left).cursor(), 0);
        assert!(app.take_delete_request().is_none());

        app.handle_action(Action::Cancel);
        assert!(!app.delete_dialog_open());
        assert!(!app.is_quitting());
        assert!(app.take_delete_request().is_none());
    }

    fn type_into_link(app: &mut App, text: &str) {
        for character in text.chars() {
            app.handle_link_input(LinkInput::Char(character));
        }
    }

    #[test]
    fn symbolic_link_dialog_submits_target_and_name() {
        let mut app = app_with_selected_file("/dir", "ignored.txt");
        app.handle_action(Action::Symlink);
        assert!(app.link_dialog_open());
        assert!(
            app.link_dialog()
                .is_some_and(|d| d.kind() == LinkKind::Symbolic)
        );

        type_into_link(&mut app, "target.txt");
        app.handle_link_input(LinkInput::NextField);
        type_into_link(&mut app, "alias");
        app.handle_link_input(LinkInput::Confirm);

        let request = app.take_link_request().expect("link request");
        assert_eq!(request.panel, PanelId::Left);
        assert_eq!(request.kind, LinkKind::Symbolic);
        assert_eq!(request.target, PathBuf::from("target.txt"));
        assert_eq!(request.directory, PathBuf::from("/dir"));
        assert_eq!(request.name, OsString::from("alias"));
        assert!(!request.allow_dangling);
        assert!(app.link_dialog_open(), "dialog waits for the backend");
    }

    #[test]
    fn hardlink_dialog_targets_the_selected_entry_and_asks_for_a_name() {
        let mut app = app_with_selected_file("/dir", "orig.txt");
        app.handle_action(Action::Hardlink);
        assert!(app.link_dialog_open());
        let dialog = app.link_dialog().expect("dialog");
        assert_eq!(dialog.kind(), LinkKind::Hard);
        assert_eq!(dialog.source(), Some(Path::new("/dir/orig.txt")));

        type_into_link(&mut app, "hard.txt");
        app.handle_link_input(LinkInput::Confirm);

        let request = app.take_link_request().expect("link request");
        assert_eq!(request.kind, LinkKind::Hard);
        assert_eq!(request.target, PathBuf::from("/dir/orig.txt"));
        assert_eq!(request.name, OsString::from("hard.txt"));
    }

    #[test]
    fn hardlink_dialog_requires_a_selected_entry() {
        let mut app = app_in_directory("/dir");
        app.handle_action(Action::Hardlink);

        assert!(!app.link_dialog_open());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("no entry")),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn existing_link_target_keeps_the_dialog_open_with_the_path() {
        let mut app = app_with_selected_file("/dir", "orig.txt");
        app.handle_action(Action::Symlink);
        type_into_link(&mut app, "target.txt");
        app.handle_link_input(LinkInput::NextField);
        type_into_link(&mut app, "taken");
        app.handle_link_input(LinkInput::Confirm);
        let request = app.take_link_request().expect("link request");
        let error = CoreError::io(
            "/dir/taken",
            std::io::Error::from(std::io::ErrorKind::AlreadyExists),
        );

        app.finish_link(&request, Err(error));

        assert!(app.link_dialog_open());
        assert!(
            app.link_dialog()
                .and_then(LinkDialog::error)
                .is_some_and(
                    |error| error.contains("already exists") && error.contains("/dir/taken")
                ),
            "error: {:?}",
            app.link_dialog().and_then(LinkDialog::error)
        );
        assert!(!app.link_confirm_open());
        assert!(app.take_listing_requests().is_empty());
    }

    #[test]
    fn dangling_symlink_requires_explicit_confirmation() {
        let mut app = app_with_selected_file("/dir", "ignored.txt");
        app.handle_action(Action::Symlink);
        type_into_link(&mut app, "missing");
        app.handle_link_input(LinkInput::NextField);
        type_into_link(&mut app, "broken");
        app.handle_link_input(LinkInput::Confirm);
        let request = app.take_link_request().expect("link request");

        app.finish_link(
            &request,
            Err(CoreError::dangling_symlink(Path::new("missing"))),
        );

        assert!(app.link_confirm_open());
        assert!(
            app.take_link_request().is_none(),
            "must wait for confirmation"
        );
        let confirm = app.link_confirm().expect("confirmation");
        assert!(
            confirm.message().contains("missing"),
            "message: {}",
            confirm.message()
        );
        assert!(
            confirm.message().contains("/dir/broken"),
            "message: {}",
            confirm.message()
        );
        assert!(app.notice().is_none());

        app.handle_confirm_input(FilterInput::Cancel);
        assert!(!app.link_confirm_open());
        assert!(app.link_dialog_open());
        assert!(
            app.link_dialog()
                .and_then(LinkDialog::error)
                .is_some_and(|error| error.contains("cancelled"))
        );
        assert!(app.take_link_request().is_none());

        app.handle_link_input(LinkInput::Confirm);
        let retry = app.take_link_request().expect("retry request");
        app.finish_link(
            &retry,
            Err(CoreError::dangling_symlink(Path::new("missing"))),
        );
        app.handle_confirm_input(FilterInput::Confirm);
        let confirmed = app.take_link_request().expect("confirmed request");
        assert!(confirmed.allow_dangling);
        assert_eq!(confirmed.name, OsString::from("broken"));
    }

    #[test]
    fn successful_link_closes_the_dialog_and_focuses_the_new_entry() {
        let mut app = app_with_selected_file("/dir", "orig.txt");
        app.handle_action(Action::Hardlink);
        type_into_link(&mut app, "hard.txt");
        app.handle_link_input(LinkInput::Confirm);
        let request = app.take_link_request().expect("link request");

        app.finish_link(&request, Ok(PathBuf::from("/dir/hard.txt")));

        assert!(!app.link_dialog_open());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Created hard link /dir/hard.txt")),
            "notice: {:?}",
            app.notice()
        );
        assert_eq!(
            app.take_listing_requests(),
            vec![(PanelId::Left, PathBuf::from("/dir"))]
        );
    }

    #[test]
    fn link_dialog_is_modal_for_actions_and_pointer() {
        let mut app = app_with_selected_file("/dir", "orig.txt");
        app.set_viewport(viewport());
        app.handle_action(Action::Symlink);

        app.handle_action(Action::MoveDown);
        app.handle_action(Action::Open);
        app.handle_action(Action::Delete);
        app.handle_pointer(
            PointerEvent {
                column: 5,
                row: 2,
                kind: PointerKind::ContextMenu,
            },
            viewport(),
        );
        assert!(app.link_dialog_open());
        assert!(!app.delete_dialog_open());
        assert!(app.context_menu().is_none());
        assert_eq!(app.panel(PanelId::Left).cursor(), 0);

        app.handle_link_input(LinkInput::Cancel);
        assert!(!app.link_dialog_open());
    }

    fn app_with_metadata_file(
        directory: &str,
        name: &str,
        permissions: u32,
        uid: u32,
        gid: u32,
    ) -> App {
        let mut app = app_in_directory(directory);
        let path = Path::new(directory).join(name);
        let mut entry = listing_entry(name, EntryKind::Regular, path.to_str().expect("utf8"));
        entry.permissions = Some(permissions);
        entry.uid = Some(uid);
        entry.gid = Some(gid);
        app.panel_mut(PanelId::Left).set_entries(vec![entry]);
        app
    }

    fn type_into_permission(app: &mut App, text: &str) {
        for character in text.chars() {
            app.handle_permission_input(PermissionInput::Char(character));
        }
    }

    #[test]
    fn chmod_dialog_submits_a_valid_octal_mode() {
        let mut app = app_with_metadata_file("/dir", "file.txt", 0o644, 1000, 1000);
        app.handle_action(Action::Chmod);

        assert!(app.permission_dialog_open());
        let dialog = app.permission_dialog().expect("permission dialog");
        assert_eq!(dialog.kind(), PermissionKind::Mode);
        assert_eq!(dialog.target(), Path::new("/dir/file.txt"));
        assert_eq!(dialog.target_name(), "file.txt");
        assert_eq!(dialog.current_permissions(), Some(0o644));

        type_into_permission(&mut app, "0640");
        assert_eq!(
            app.permission_dialog()
                .and_then(PermissionDialog::mode_preview),
            Some("0640 (rw-r-----)".to_owned())
        );
        app.handle_permission_input(PermissionInput::Confirm);

        let request = app.take_permission_request().expect("permission request");
        assert_eq!(request.panel, PanelId::Left);
        assert_eq!(request.target, PathBuf::from("/dir/file.txt"));
        assert_eq!(request.change, PermissionChange::Mode(0o640));
        assert!(app.permission_dialog_open(), "dialog waits for backend");
    }

    #[test]
    fn chmod_rejects_invalid_modes_and_keeps_the_dialog_open() {
        let mut app = app_with_metadata_file("/dir", "file.txt", 0o644, 1000, 1000);
        app.handle_action(Action::Chmod);

        type_into_permission(&mut app, "888");
        app.handle_permission_input(PermissionInput::Confirm);
        assert!(app.take_permission_request().is_none());
        assert!(app.permission_dialog_open());
        assert!(
            app.permission_dialog()
                .and_then(PermissionDialog::error)
                .is_some_and(
                    |error| error.contains("Invalid mode") && error.contains("octal digits")
                ),
            "error: {:?}",
            app.permission_dialog().and_then(PermissionDialog::error)
        );

        for _ in 0..3 {
            app.handle_permission_input(PermissionInput::Backspace);
        }
        type_into_permission(&mut app, "10000");
        app.handle_permission_input(PermissionInput::Confirm);
        assert!(app.take_permission_request().is_none());
        assert!(
            app.permission_dialog()
                .and_then(PermissionDialog::error)
                .is_some_and(|error| error.contains("between 0 and 7777")),
            "error: {:?}",
            app.permission_dialog().and_then(PermissionDialog::error)
        );

        app.handle_permission_input(PermissionInput::Cancel);
        assert!(!app.permission_dialog_open());
        assert!(app.take_permission_request().is_none());
    }

    #[test]
    fn sudo_permission_request_requires_exact_confirmation_and_preserves_raw_path() {
        let mut app = app_in_directory("/work");
        let target = PathBuf::from(OsString::from_vec(b"/work/file-\xff".to_vec()));
        let request = PermissionRequest {
            panel: PanelId::Left,
            target: target.clone(),
            change: PermissionChange::Mode(0o640),
        };

        assert!(app.offer_privileged_permission(request.clone(), "permission denied"));
        let dialog = app.privilege_confirm().expect("sudo confirmation");
        assert!(dialog.title().contains("sudo"));
        assert!(dialog.message().contains("chmod 0640"));
        assert!(dialog.message().contains("permission denied"));

        app.handle_confirm_input(FilterInput::Confirm);

        assert_eq!(app.take_privileged_permission_request(), Some(request));
        assert!(!app.privilege_confirm_open());
    }

    #[test]
    fn sudo_permission_request_is_refused_in_read_only_and_root_modes() {
        let request = PermissionRequest {
            panel: PanelId::Left,
            target: PathBuf::from("/work/file"),
            change: PermissionChange::Owner {
                uid: 1000,
                gid: 1000,
            },
        };
        let mut read_only = App::with_options(ShellOptions {
            read_only: true,
            ..ShellOptions::default()
        });
        assert!(!read_only.offer_privileged_permission(request.clone(), "permission denied"));
        assert!(!read_only.privilege_confirm_open());

        let mut root = App::with_options(ShellOptions {
            running_as_root: true,
            ..ShellOptions::default()
        });
        assert!(root.running_as_root());
        assert!(!root.offer_privileged_permission(request, "permission denied"));
        assert!(!root.privilege_confirm_open());
    }

    #[test]
    fn sudo_permission_confirmation_can_be_cancelled_without_a_request() {
        let mut app = app_in_directory("/work");
        let request = PermissionRequest {
            panel: PanelId::Left,
            target: PathBuf::from("/work/file"),
            change: PermissionChange::Owner {
                uid: 1000,
                gid: 1000,
            },
        };
        assert!(app.offer_privileged_permission(request, "permission denied"));

        app.handle_confirm_input(FilterInput::Cancel);

        assert!(!app.privilege_confirm_open());
        assert!(app.take_privileged_permission_request().is_none());
        assert_eq!(
            app.notice(),
            Some("Sudo request cancelled; nothing was changed.")
        );
    }

    #[test]
    fn sudo_arguments_keep_mode_owner_and_non_utf8_target_literal() {
        let raw_target = PathBuf::from(OsString::from_vec(b"/work/file-\xfe".to_vec()));
        let chmod = PermissionRequest {
            panel: PanelId::Left,
            target: raw_target.clone(),
            change: PermissionChange::Mode(0o604),
        };
        let chown = PermissionRequest {
            panel: PanelId::Left,
            target: raw_target.clone(),
            change: PermissionChange::Owner { uid: 12, gid: 34 },
        };

        assert_eq!(
            sudo_permission_arguments(&chmod),
            vec![
                OsString::from("--"),
                OsString::from("chmod"),
                OsString::from("--"),
                OsString::from("0604"),
                raw_target.as_os_str().to_os_string(),
            ]
        );
        assert_eq!(
            sudo_permission_arguments(&chown),
            vec![
                OsString::from("--"),
                OsString::from("chown"),
                OsString::from("--"),
                OsString::from("12:34"),
                raw_target.into_os_string(),
            ]
        );
    }

    #[test]
    fn chmod_success_reports_result_with_symbolic_permissions_and_keeps_focus() {
        let mut app = app_with_metadata_file("/dir", "file.txt", 0o644, 1000, 1000);
        app.handle_action(Action::Chmod);
        type_into_permission(&mut app, "0640");
        app.handle_permission_input(PermissionInput::Confirm);
        let request = app.take_permission_request().expect("permission request");

        app.finish_permission(&request, Ok(()));

        assert!(!app.permission_dialog_open());
        assert!(
            app.notice().is_some_and(|notice| {
                notice.contains("Changed permissions of /dir/file.txt to 0640 (rw-r-----)")
            }),
            "notice: {:?}",
            app.notice()
        );
        assert_eq!(
            app.take_listing_requests(),
            vec![(PanelId::Left, PathBuf::from("/dir"))]
        );

        let other = listing_entry("other.txt", EntryKind::Regular, "/dir/other.txt");
        app.apply_listing(
            PanelId::Left,
            Path::new("/dir"),
            vec![
                other,
                app_with_metadata_file("/dir", "file.txt", 0o640, 1000, 1000)
                    .panel(PanelId::Left)
                    .entries()[0]
                    .clone(),
            ],
        );
        assert_eq!(
            app.panel(PanelId::Left)
                .current_entry(true)
                .map(|entry| entry.name.as_str()),
            Some("file.txt")
        );
        assert!(app.notice().is_some(), "focus must keep the success notice");
    }

    #[test]
    fn chmod_error_keeps_the_dialog_open_with_the_exact_path() {
        let mut app = app_with_metadata_file("/dir", "file.txt", 0o644, 1000, 1000);
        app.handle_action(Action::Chmod);
        type_into_permission(&mut app, "0640");
        app.handle_permission_input(PermissionInput::Confirm);
        let request = app.take_permission_request().expect("permission request");
        let error = CoreError::io(
            "/dir/file.txt",
            std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        );

        app.finish_permission(&request, Err(error));

        assert!(app.permission_dialog_open());
        let message = app
            .permission_dialog()
            .and_then(PermissionDialog::error)
            .expect("error stored in dialog");
        assert!(
            message.contains("Cannot change permissions")
                && message.contains("/dir/file.txt")
                && message.contains("permission denied"),
            "message: {message}"
        );
        assert!(app.take_listing_requests().is_empty());
    }

    #[test]
    fn chown_dialog_switches_fields_and_submits_numeric_ids() {
        let mut app = app_with_metadata_file("/dir", "file.txt", 0o600, 1000, 1000);
        app.handle_action(Action::Chown);

        assert!(app.permission_dialog_open());
        let dialog = app.permission_dialog().expect("permission dialog");
        assert_eq!(dialog.kind(), PermissionKind::Owner);
        assert_eq!(dialog.current_uid(), Some(1000));
        assert_eq!(dialog.current_gid(), Some(1000));
        assert_eq!(dialog.field(), OwnerField::Uid);

        type_into_permission(&mut app, "0");
        app.handle_permission_input(PermissionInput::NextField);
        assert_eq!(
            app.permission_dialog().map(PermissionDialog::field),
            Some(OwnerField::Gid)
        );
        type_into_permission(&mut app, "1234");
        assert_eq!(
            app.permission_dialog()
                .and_then(PermissionDialog::owner_preview),
            Some("0:1234".to_owned())
        );
        app.handle_permission_input(PermissionInput::Confirm);

        let request = app.take_permission_request().expect("permission request");
        assert_eq!(
            request.change,
            PermissionChange::Owner { uid: 0, gid: 1234 }
        );
        assert_eq!(request.target, PathBuf::from("/dir/file.txt"));
        assert!(app.permission_dialog_open(), "dialog waits for backend");
    }

    #[test]
    fn chown_rejects_missing_and_non_numeric_ids() {
        let mut app = app_with_metadata_file("/dir", "file.txt", 0o600, 1000, 1000);
        app.handle_action(Action::Chown);

        type_into_permission(&mut app, "12x");
        app.handle_permission_input(PermissionInput::Confirm);
        assert!(app.take_permission_request().is_none());
        assert!(
            app.permission_dialog()
                .and_then(PermissionDialog::error)
                .is_some_and(
                    |error| error.contains("Invalid UID") && error.contains("decimal digits")
                ),
            "error: {:?}",
            app.permission_dialog().and_then(PermissionDialog::error)
        );

        for _ in 0..3 {
            app.handle_permission_input(PermissionInput::Backspace);
        }
        type_into_permission(&mut app, "1000");
        app.handle_permission_input(PermissionInput::Confirm);
        assert!(app.take_permission_request().is_none());
        assert!(
            app.permission_dialog()
                .and_then(PermissionDialog::error)
                .is_some_and(|error| error.contains("Invalid GID")),
            "error: {:?}",
            app.permission_dialog().and_then(PermissionDialog::error)
        );

        app.handle_permission_input(PermissionInput::Cancel);
        assert!(!app.permission_dialog_open());
        assert!(app.take_permission_request().is_none());
    }

    #[test]
    fn chown_success_reports_owner_and_path_and_keeps_focus() {
        let mut app = app_with_metadata_file("/dir", "file.txt", 0o600, 1000, 1000);
        app.handle_action(Action::Chown);
        type_into_permission(&mut app, "0");
        app.handle_permission_input(PermissionInput::NextField);
        type_into_permission(&mut app, "1234");
        app.handle_permission_input(PermissionInput::Confirm);
        let request = app.take_permission_request().expect("permission request");

        app.finish_permission(&request, Ok(()));

        assert!(!app.permission_dialog_open());
        assert!(
            app.notice().is_some_and(|notice| {
                notice.contains("Changed owner of /dir/file.txt to 0:1234")
            }),
            "notice: {:?}",
            app.notice()
        );
        assert_eq!(
            app.take_listing_requests(),
            vec![(PanelId::Left, PathBuf::from("/dir"))]
        );
    }

    #[test]
    fn chown_permission_error_keeps_the_dialog_open_with_path() {
        let mut app = app_with_metadata_file("/dir", "file.txt", 0o600, 1000, 1000);
        app.handle_action(Action::Chown);
        type_into_permission(&mut app, "0");
        app.handle_permission_input(PermissionInput::NextField);
        type_into_permission(&mut app, "0");
        app.handle_permission_input(PermissionInput::Confirm);
        let request = app.take_permission_request().expect("permission request");
        let error = CoreError::io(
            "/dir/file.txt",
            std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        );

        app.finish_permission(&request, Err(error));

        assert!(app.permission_dialog_open());
        let message = app
            .permission_dialog()
            .and_then(PermissionDialog::error)
            .expect("error stored in dialog");
        assert!(
            message.contains("Cannot change owner")
                && message.contains("/dir/file.txt")
                && message.contains("permission denied"),
            "message: {message}"
        );
        assert!(app.take_listing_requests().is_empty());
    }

    #[test]
    fn permission_dialog_requires_a_selected_entry() {
        let mut app = app_in_directory("/dir");
        app.handle_action(Action::Chmod);
        assert!(!app.permission_dialog_open());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("no entry") && notice.contains("permissions")),
            "notice: {:?}",
            app.notice()
        );

        app.handle_action(Action::Chown);
        assert!(!app.permission_dialog_open());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("no entry") && notice.contains("owner")),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn permission_dialog_is_modal_for_actions_and_pointer() {
        let mut app = app_with_metadata_file("/dir", "file.txt", 0o644, 1000, 1000);
        app.set_viewport(viewport());
        app.handle_action(Action::Chmod);

        app.handle_action(Action::MoveDown);
        app.handle_action(Action::Open);
        app.handle_action(Action::Delete);
        app.handle_pointer(
            PointerEvent {
                column: 5,
                row: 2,
                kind: PointerKind::ContextMenu,
            },
            viewport(),
        );
        assert!(app.permission_dialog_open());
        assert!(!app.delete_dialog_open());
        assert!(app.context_menu().is_none());
        assert_eq!(app.panel(PanelId::Left).cursor(), 0);

        app.handle_action(Action::Cancel);
        assert!(!app.permission_dialog_open());
        assert!(!app.is_quitting());
    }

    #[test]
    fn search_action_opens_dialog_and_cycles_modes_without_function_keys() {
        use crate::search_dialog::SearchMode;

        let mut app = app_in_directory("/dir");
        app.handle_action(Action::Search);
        assert!(app.search_dialog_open());
        assert_eq!(
            app.search_dialog().map(SearchDialog::mode),
            Some(SearchMode::Name)
        );

        app.handle_search_input(SearchInput::NextMode);
        assert_eq!(
            app.search_dialog().map(SearchDialog::mode),
            Some(SearchMode::Mask)
        );
        for _ in 1..SearchMode::ALL.len() {
            app.handle_search_input(SearchInput::NextMode);
        }
        assert_eq!(
            app.search_dialog().map(SearchDialog::mode),
            Some(SearchMode::Name)
        );
        app.handle_search_input(SearchInput::PreviousMode);
        assert_eq!(
            app.search_dialog().map(SearchDialog::mode),
            Some(SearchMode::CompareFiles)
        );

        app.handle_search_input(SearchInput::Cancel);
        assert!(!app.search_dialog_open());
        assert!(!app.is_quitting());
        assert!(app.notice().is_none());
    }

    #[test]
    fn search_dialog_submits_a_request_for_the_active_directory() {
        let mut app = app_in_directory("/dir");
        app.handle_action(Action::Search);
        for character in "alpha".chars() {
            app.handle_search_input(SearchInput::Char(character));
        }
        app.handle_search_input(SearchInput::Run);

        assert!(!app.search_dialog_open());
        let request = app.take_search_request().expect("search request");
        match request {
            SearchRequest::Search {
                title,
                options,
                tools,
            } => {
                assert_eq!(title, "Name");
                assert_eq!(options.root, PathBuf::from("/dir"));
                assert_eq!(options.query.name.as_deref(), Some("alpha"));
                assert!(options.recursive);
                assert!(!options.include_hidden);
                assert!(!tools.is_enabled());
            }
            other => panic!("unexpected request {other:?}"),
        }
    }

    #[test]
    fn search_dialog_invalid_regex_keeps_dialog_open_with_error() {
        let mut app = app_in_directory("/dir");
        app.handle_action(Action::Search);
        for _ in 0..3 {
            app.handle_search_input(SearchInput::NextMode);
        }
        app.handle_search_input(SearchInput::Char('['));
        app.handle_search_input(SearchInput::Run);

        assert!(app.search_dialog_open());
        assert!(app.take_search_request().is_none());
        assert!(
            app.search_dialog()
                .and_then(SearchDialog::error)
                .is_some_and(|error| error.contains("Invalid regex")),
            "error: {:?}",
            app.search_dialog().and_then(SearchDialog::error)
        );
    }

    #[test]
    fn saved_filters_validate_preserve_existing_and_do_not_lose_data() {
        use rcommander_config::SavedFilterMode;

        let mut app = app_in_directory("/dir");
        app.config.search.saved_filters.push(SavedFilter {
            name: "Existing".to_owned(),
            mode: SavedFilterMode::Name,
            query: "old".to_owned(),
            recursive: true,
            include_hidden: false,
        });
        app.handle_action(Action::Search);
        for character in "notes".chars() {
            app.handle_search_input(SearchInput::Char(character));
        }
        for _ in 0..3 {
            app.handle_search_input(SearchInput::NextField);
        }
        for character in "Docs".chars() {
            app.handle_search_input(SearchInput::Char(character));
        }
        app.handle_search_input(SearchInput::Save);

        assert!(app.search_dialog().is_some());
        assert!(app.notice().is_some_and(|notice| notice.contains("Docs")));
        assert_eq!(app.config().search.saved_filters.len(), 2);
        let saved = app
            .config()
            .search
            .saved_filters
            .iter()
            .find(|filter| filter.name == "Docs")
            .expect("saved filter");
        assert_eq!(saved.mode, SavedFilterMode::Name);
        assert_eq!(saved.query, "notes");
        assert!(saved.recursive);
        assert!(
            app.config()
                .search
                .saved_filters
                .iter()
                .any(|filter| filter.name == "Existing" && filter.query == "old")
        );

        app.handle_search_input(SearchInput::NextMode);
        assert_eq!(
            app.search_dialog().map(SearchDialog::mode),
            Some(crate::search_dialog::SearchMode::Mask)
        );
        for character in "*.rs".chars() {
            app.handle_search_input(SearchInput::Char(character));
        }
        for _ in 0..3 {
            app.handle_search_input(SearchInput::NextField);
        }
        for character in "Docs".chars() {
            app.handle_search_input(SearchInput::Char(character));
        }
        app.handle_search_input(SearchInput::Save);
        assert_eq!(app.config().search.saved_filters.len(), 2);
        assert!(
            app.config()
                .search
                .saved_filters
                .iter()
                .any(|filter| filter.name == "Docs"
                    && filter.mode == SavedFilterMode::Mask
                    && filter.query == "*.rs")
        );

        let before = app.config().search.saved_filters.clone();
        for _ in 0..3 {
            app.handle_search_input(SearchInput::NextMode);
        }
        assert_eq!(
            app.search_dialog().map(SearchDialog::mode),
            Some(crate::search_dialog::SearchMode::Size)
        );
        for character in "nonsense".chars() {
            app.handle_search_input(SearchInput::Char(character));
        }
        for _ in 0..3 {
            app.handle_search_input(SearchInput::NextField);
        }
        for character in "Bad".chars() {
            app.handle_search_input(SearchInput::Char(character));
        }
        app.handle_search_input(SearchInput::Save);
        assert_eq!(app.config().search.saved_filters, before);
        assert!(
            app.search_dialog().and_then(SearchDialog::error).is_some(),
            "invalid saved filter must report an error"
        );

        let roundtrip = app.config().to_toml_string().expect("serialize config");
        assert_eq!(
            Config::from_toml_str(&roundtrip).expect("parse config"),
            *app.config()
        );
    }

    #[test]
    fn virtual_panel_navigates_opens_results_and_closes_with_escape() {
        let mut app = App::new();
        app.start_both(Path::new("/work"));
        let _ = app.take_listing_requests();
        let mut b = PanelEntry::new("b.txt", EntryKind::Regular);
        b.path = PathBuf::from("/work/b.txt");
        let mut a = PanelEntry::new("a.txt", EntryKind::Regular);
        a.path = PathBuf::from("/work/a.txt");
        app.panel_mut(PanelId::Left).set_entries(vec![b, a]);
        app.set_viewport(viewport());
        app.apply_search_outcome(SearchOutcome {
            title: "Name".to_owned(),
            entries: vec![
                ResultEntry::new(PathBuf::from("/work/a.txt"), "a.txt", "10 B"),
                ResultEntry::new(PathBuf::from("/work/sub"), "sub", "directory")
                    .with_directory(true),
            ],
            summary: "2 result(s)".to_owned(),
            errors: Vec::new(),
        });
        assert!(app.virtual_panel_open());

        app.handle_virtual_panel_input(VirtualPanelInput::Down);
        assert_eq!(app.virtual_panel().map(VirtualPanel::cursor), Some(1));
        app.handle_virtual_panel_input(VirtualPanelInput::End);
        assert_eq!(app.virtual_panel().map(VirtualPanel::cursor), Some(1));
        app.handle_virtual_panel_input(VirtualPanelInput::Home);
        assert_eq!(app.virtual_panel().map(VirtualPanel::cursor), Some(0));
        app.handle_virtual_panel_input(VirtualPanelInput::PageDown);
        assert_eq!(app.virtual_panel().map(VirtualPanel::cursor), Some(1));
        app.handle_virtual_panel_input(VirtualPanelInput::PageUp);
        assert_eq!(app.virtual_panel().map(VirtualPanel::cursor), Some(0));

        app.handle_virtual_panel_input(VirtualPanelInput::Open);
        assert!(!app.virtual_panel_open());
        assert!(
            app.panel(PanelId::Left)
                .is_current_directory(Path::new("/work"))
        );
        assert_eq!(
            app.panel(PanelId::Left)
                .current_entry(true)
                .map(|entry| entry.path.clone()),
            Some(PathBuf::from("/work/a.txt"))
        );

        app.apply_search_outcome(SearchOutcome {
            title: "Empty directories".to_owned(),
            entries: vec![
                ResultEntry::new(PathBuf::from("/work/sub"), "sub", "empty directory")
                    .with_directory(true),
            ],
            summary: "1 empty directory".to_owned(),
            errors: Vec::new(),
        });
        app.handle_virtual_panel_input(VirtualPanelInput::Open);
        assert!(
            app.panel(PanelId::Left)
                .is_current_directory(Path::new("/work/sub"))
        );
        assert_eq!(
            app.take_listing_requests(),
            vec![(PanelId::Left, PathBuf::from("/work/sub"))]
        );

        app.apply_search_outcome(SearchOutcome {
            title: "Empty".to_owned(),
            entries: Vec::new(),
            summary: "0 result(s)".to_owned(),
            errors: Vec::new(),
        });
        assert!(app.virtual_panel().is_some_and(VirtualPanel::is_empty));
        app.handle_virtual_panel_input(VirtualPanelInput::Close);
        assert!(!app.virtual_panel_open());
        assert!(!app.is_quitting());
    }

    #[test]
    fn failed_search_outcomes_keep_an_exact_error_message() {
        let mut app = App::new();
        app.apply_search_outcome(SearchOutcome {
            title: "Regex".to_owned(),
            entries: Vec::new(),
            summary: "0 result(s)".to_owned(),
            errors: vec!["invalid pattern '[' at /work".to_owned()],
        });
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("invalid pattern")),
            "notice: {:?}",
            app.notice()
        );
        assert_eq!(
            app.virtual_panel()
                .map(VirtualPanel::errors)
                .unwrap_or(&[])
                .first()
                .map(String::as_str),
            Some("invalid pattern '[' at /work")
        );

        app.finish_search_failure("Cannot start search worker: too many threads");
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("too many threads")),
            "notice: {:?}",
            app.notice()
        );
        app.handle_virtual_panel_input(VirtualPanelInput::Close);
        assert!(!app.virtual_panel_open());
    }

    #[test]
    fn quick_preview_toggles_in_the_other_panel_and_escape_closes_it() {
        let temp = tempfile::tempdir().expect("tempdir");
        let file = temp.path().join("note.txt");
        std::fs::write(&file, b"hello preview\nsecond line\n").expect("write");

        let mut app = App::new();
        app.start_both(temp.path());
        let _ = app.take_listing_requests();
        let mut entry = PanelEntry::new("note.txt", EntryKind::Regular);
        entry.path = file.clone();
        app.panel_mut(PanelId::Left).set_entries(vec![entry]);

        app.handle_action(Action::QuickPreview);
        let preview = app.quick_preview().expect("preview open");
        assert_eq!(preview.source_panel, PanelId::Left);
        assert_eq!(preview.target_panel, PanelId::Right);
        assert_eq!(preview.path, file);
        let data = preview.preview.as_ref().expect("text preview");
        assert_eq!(data.kind, rcommander_search::PreviewKind::Text);
        assert!(data.content.contains("hello preview"));
        assert_eq!(preview.kind_label(), "text");
        assert!(app.notice().is_none());

        app.handle_action(Action::QuickPreview);
        assert!(!app.quick_preview_open());

        app.handle_action(Action::QuickPreview);
        assert!(app.quick_preview_open());
        app.handle_action(Action::Cancel);
        assert!(!app.quick_preview_open());
        assert!(!app.is_quitting());

        let missing = temp.path().join("missing.txt");
        let mut missing_entry = PanelEntry::new("missing.txt", EntryKind::Regular);
        missing_entry.path = missing.clone();
        app.panel_mut(PanelId::Left)
            .set_entries(vec![missing_entry]);
        app.handle_action(Action::QuickPreview);
        let preview = app.quick_preview().expect("error preview");
        let error = preview.preview.as_ref().expect_err("missing file");
        assert!(
            error.contains(&missing.display().to_string()),
            "error: {error}"
        );
        assert_eq!(preview.kind_label(), "error");
        app.handle_action(Action::Cancel);
        assert!(!app.quick_preview_open());
    }

    #[test]
    fn quick_preview_preserves_regex_selection_marks() {
        let temp = tempfile::tempdir().expect("tempdir");
        let alpha = temp.path().join("alpha.txt");
        let log = temp.path().join("beta.log");
        std::fs::write(&alpha, b"alpha body").expect("write alpha");
        std::fs::write(&log, b"beta body").expect("write beta");

        let mut app = App::new();
        app.start_both(temp.path());
        let _ = app.take_listing_requests();
        let mut entries = Vec::new();
        for (name, path) in [("alpha.txt", &alpha), ("beta.log", &log)] {
            let mut entry = PanelEntry::new(name, EntryKind::Regular);
            entry.path = path.clone();
            entries.push(entry);
        }
        app.panel_mut(PanelId::Left).set_entries(entries);

        app.handle_action(Action::SelectByRegex);
        for character in ".*\\.txt$".chars() {
            app.handle_selection_input(FilterInput::Char(character));
        }
        app.handle_selection_input(FilterInput::Confirm);
        assert_eq!(app.panel(PanelId::Left).marked_count(), 1);
        assert!(app.panel(PanelId::Left).is_marked(&alpha));

        app.handle_action(Action::QuickPreview);
        assert!(app.quick_preview_open());
        app.handle_action(Action::Cancel);
        assert!(!app.quick_preview_open());
        assert_eq!(app.panel(PanelId::Left).marked_count(), 1);
        assert!(app.panel(PanelId::Left).is_marked(&alpha));
        assert!(!app.panel(PanelId::Left).is_marked(&log));
        assert!(!app.is_quitting());
    }

    #[test]
    fn measured_directory_sizes_update_listed_entries_and_survive_relisting() {
        let mut app = App::new();
        app.start_both(Path::new("/work"));
        let _ = app.take_listing_requests();
        let mut entry = PanelEntry::new("sub", EntryKind::Directory);
        entry.path = PathBuf::from("/work/sub");
        entry.size = Some(4096);
        app.panel_mut(PanelId::Left).set_entries(vec![entry]);

        assert!(app.apply_directory_size(Path::new("/work/sub"), 2048));
        assert_eq!(app.panel(PanelId::Left).entries()[0].size, Some(2048));
        assert!(app.has_directory_size(Path::new("/work/sub")));

        let mut fresh = PanelEntry::new("sub", EntryKind::Directory);
        fresh.path = PathBuf::from("/work/sub");
        fresh.size = Some(4096);
        app.apply_listing(PanelId::Left, Path::new("/work"), vec![fresh]);
        assert_eq!(app.panel(PanelId::Left).entries()[0].size, Some(2048));
    }
    #[test]
    fn pause_and_resume_requests_follow_queue_state_and_explain_invalid_states() {
        use rcommander_core::queue::OperationOutcome;

        let mut app = App::new();
        app.handle_action(Action::PauseTransfer);
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("No transfer is running")),
            "notice: {:?}",
            app.notice()
        );
        assert!(!app.take_transfer_pause_request());

        app.handle_action(Action::ResumeTransfer);
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("No transfer is paused")),
            "notice: {:?}",
            app.notice()
        );
        assert!(!app.take_transfer_resume_request());

        app.apply_transfer_queue_event(QueueEvent::StateChanged {
            id: 7,
            label: "queued job".to_owned(),
            state: OperationState::Queued,
        });
        app.handle_action(Action::PauseTransfer);
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("queued and cannot be paused")),
            "notice: {:?}",
            app.notice()
        );
        assert!(!app.take_transfer_pause_request());

        app.apply_transfer_queue_event(QueueEvent::StateChanged {
            id: 7,
            label: "queued job".to_owned(),
            state: OperationState::Running,
        });
        assert_eq!(app.running_transfer_count(), 1);
        assert_eq!(app.active_transfer_id(), Some(7));
        app.handle_action(Action::PauseTransfer);
        assert!(app.take_transfer_pause_request());
        app.handle_action(Action::ResumeTransfer);
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("already running")),
            "notice: {:?}",
            app.notice()
        );
        assert!(!app.take_transfer_resume_request());

        app.apply_transfer_queue_event(QueueEvent::StateChanged {
            id: 7,
            label: "queued job".to_owned(),
            state: OperationState::Paused,
        });
        assert_eq!(app.paused_transfer_count(), 1);
        assert_eq!(app.active_transfer_id(), Some(7));
        assert!(
            app.notice().is_some_and(|notice| {
                notice.contains("paused at a safe checkpoint") && notice.contains("staging")
            }),
            "notice: {:?}",
            app.notice()
        );
        app.handle_action(Action::PauseTransfer);
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("already paused")),
            "notice: {:?}",
            app.notice()
        );
        assert!(!app.take_transfer_pause_request());
        app.handle_action(Action::ResumeTransfer);
        assert!(app.take_transfer_resume_request());

        app.apply_transfer_queue_event(QueueEvent::StateChanged {
            id: 7,
            label: "queued job".to_owned(),
            state: OperationState::Running,
        });
        assert_eq!(app.paused_transfer_count(), 0);
        assert_eq!(app.running_transfer_count(), 1);
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("resumed")),
            "notice: {:?}",
            app.notice()
        );

        app.apply_transfer_queue_event(QueueEvent::Finished {
            id: 7,
            outcome: OperationOutcome::Cancelled,
        });
        assert_eq!(app.running_transfer_count(), 0);
        assert_eq!(app.active_transfer_id(), None);
        assert!(!app.take_transfer_pause_request());
        assert!(!app.take_transfer_resume_request());
    }

    fn app_with_two_directories(left: &Path, right: &Path) -> App {
        let mut app = App::new();
        app.panel_mut(PanelId::Left).visit_directory(left);
        app.panel_mut(PanelId::Right).visit_directory(right);
        let _ = app.take_listing_requests();
        app
    }

    fn sync_plan_for(app: &mut App) -> crate::sync_worker::SyncRequest {
        app.handle_action(Action::SynchronizeDirectories);
        app.take_sync_plan_request().expect("sync plan request")
    }

    #[test]
    fn sync_dialog_requires_explicit_delete_confirmation_and_refusal_keeps_data() {
        let temp = tempfile::tempdir().expect("tempdir");
        let left = temp.path().join("left");
        let right = temp.path().join("right");
        std::fs::create_dir(&left).expect("left");
        std::fs::create_dir(&right).expect("right");
        std::fs::write(left.join("new.txt"), b"new").expect("source file");
        std::fs::write(right.join("old.txt"), b"keep").expect("target file");
        let mut app = app_with_two_directories(&left, &right);

        let request = sync_plan_for(&mut app);
        assert_eq!(request.left, left);
        assert_eq!(request.right, right);
        assert_eq!(request.direction, SyncDirection::LeftToRight);
        let plan = crate::sync_worker::build_sync_plan(&request).expect("plan");
        assert!(plan.has_deletions());
        assert!(
            plan.actions.iter().any(|action| {
                action.kind == rcommander_search::SyncChangeKind::Copy
                    && action.target == right.join("new.txt")
                    && action.source.as_deref() == Some(left.join("new.txt").as_path())
            }),
            "plan must carry exact copy paths: {plan:?}"
        );
        assert!(
            plan.actions.iter().any(|action| {
                action.kind == rcommander_search::SyncChangeKind::Delete
                    && action.target == right.join("old.txt")
            }),
            "plan must carry exact delete path: {plan:?}"
        );

        app.apply_sync_plan_result(Ok(plan));
        let dialog = app.sync_dialog().expect("sync dialog");
        assert_eq!(dialog.phase(), crate::sync_dialog::SyncDialogPhase::Review);
        assert_eq!(
            dialog.deletion_targets(),
            vec![right.join("old.txt")],
            "exact deletion target must be shown"
        );

        // The first Enter only opens the explicit deletion confirmation.
        app.handle_sync_input(FilterInput::Confirm);
        assert!(
            app.take_sync_apply_request().is_none(),
            "deletion plan must not execute without explicit confirmation"
        );
        assert_eq!(
            app.sync_dialog().expect("still open").phase(),
            crate::sync_dialog::SyncDialogPhase::ConfirmDelete
        );
        assert_eq!(std::fs::read(right.join("old.txt")).expect("old"), b"keep");
        assert!(!right.join("new.txt").exists());

        // Refusing leaves both directories untouched and schedules nothing.
        app.handle_sync_input(FilterInput::Cancel);
        assert!(!app.sync_dialog_open());
        assert!(app.take_sync_apply_request().is_none());
        assert_eq!(std::fs::read(right.join("old.txt")).expect("old"), b"keep");
        assert!(!right.join("new.txt").exists());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("no changes were made")),
            "notice: {:?}",
            app.notice()
        );

        // Confirming both steps schedules one plan with explicit deletion flag.
        let request = sync_plan_for(&mut app);
        let plan = crate::sync_worker::build_sync_plan(&request).expect("plan");
        app.apply_sync_plan_result(Ok(plan));
        app.handle_sync_input(FilterInput::Confirm);
        app.handle_sync_input(FilterInput::Confirm);
        let request = app
            .take_sync_apply_request()
            .expect("confirmed apply request");
        assert!(request.confirm_deletions);
        assert_eq!(request.backend_panel, PanelId::Left);
        let backend = rcommander_fs_local::LocalBackend::new();
        let outcome = crate::sync_worker::execute_sync_plan(
            &backend,
            &request.plan,
            request.confirm_deletions,
        );
        assert!(outcome.is_completed(), "{outcome:?}");
        app.apply_sync_outcome(outcome);

        assert!(!app.sync_dialog_open());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Synchronization complete")),
            "notice: {:?}",
            app.notice()
        );
        assert_eq!(
            std::fs::read(right.join("new.txt")).expect("copied"),
            b"new"
        );
        assert!(!right.join("old.txt").exists());
        assert!(
            !app.take_listing_requests().is_empty(),
            "both panels must reload after sync"
        );
    }

    #[test]
    fn sync_dialog_refuses_conflicts_read_only_and_overlapping_roots() {
        let temp = tempfile::tempdir().expect("tempdir");
        let left = temp.path().join("left");
        let right = temp.path().join("right");
        std::fs::create_dir(&left).expect("left");
        std::fs::create_dir(&right).expect("right");
        std::fs::write(left.join("node"), b"file on source").expect("source file");
        std::fs::create_dir(right.join("node")).expect("target dir");
        std::fs::write(right.join("node/keep.txt"), b"keep").expect("keep");
        let mut app = app_with_two_directories(&left, &right);

        let request = sync_plan_for(&mut app);
        let plan = crate::sync_worker::build_sync_plan(&request).expect("plan");
        assert!(!plan.is_applicable());
        app.apply_sync_plan_result(Ok(plan));
        app.handle_sync_input(FilterInput::Confirm);
        assert!(
            app.take_sync_apply_request().is_none(),
            "conflicted plan must not be scheduled"
        );
        let dialog = app.sync_dialog().expect("dialog stays open");
        assert!(
            dialog
                .error()
                .is_some_and(|error| error.contains("conflict") && error.contains("error")),
            "error: {:?}",
            dialog.error()
        );
        assert_eq!(
            std::fs::read(right.join("node/keep.txt")).expect("keep"),
            b"keep"
        );
        app.handle_sync_input(FilterInput::Cancel);

        let mut read_only = App::with_options(ShellOptions {
            read_only: true,
            ..ShellOptions::default()
        });
        read_only.panel_mut(PanelId::Left).visit_directory(&left);
        read_only.panel_mut(PanelId::Right).visit_directory(&right);
        let _ = read_only.take_listing_requests();
        read_only.handle_action(Action::SynchronizeDirectories);
        assert!(read_only.take_sync_plan_request().is_none());
        assert!(
            read_only
                .notice()
                .is_some_and(|notice| notice.contains("Read-only mode")),
            "notice: {:?}",
            read_only.notice()
        );

        let mut same = App::new();
        same.start_both(&left);
        let _ = same.take_listing_requests();
        same.handle_action(Action::SynchronizeDirectories);
        assert!(same.take_sync_plan_request().is_none());
        assert!(
            same.notice()
                .is_some_and(|notice| notice.contains("same directory")),
            "notice: {:?}",
            same.notice()
        );
    }

    #[test]
    fn sync_right_to_left_uses_the_right_panel_as_source_and_plan_failure_is_reported() {
        let temp = tempfile::tempdir().expect("tempdir");
        let left = temp.path().join("left");
        let right = temp.path().join("right");
        std::fs::create_dir(&left).expect("left");
        std::fs::create_dir(&right).expect("right");
        std::fs::write(right.join("from-right.txt"), b"right").expect("right file");
        let mut app = app_with_two_directories(&left, &right);
        app.switch_panel();

        let request = sync_plan_for(&mut app);
        assert_eq!(request.direction, SyncDirection::RightToLeft);
        let plan = crate::sync_worker::build_sync_plan(&request).expect("plan");
        app.apply_sync_plan_result(Ok(plan));
        app.handle_sync_input(FilterInput::Confirm);
        let apply = app.take_sync_apply_request().expect("apply request");
        assert_eq!(apply.backend_panel, PanelId::Right);
        assert!(!apply.confirm_deletions);

        app.apply_sync_plan_result(Err("cannot read /missing".to_owned()));
        assert!(!app.sync_dialog_open());
        assert!(
            app.notice().is_some_and(|notice| {
                notice.contains("Cannot plan synchronization") && notice.contains("/missing")
            }),
            "notice: {:?}",
            app.notice()
        );
        app.finish_sync_failure("worker stopped");
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("worker stopped")),
            "notice: {:?}",
            app.notice()
        );
    }
    #[test]
    fn read_only_mode_refuses_every_write_action_without_requests() {
        let mut app = app_in_directory("/dir");
        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "file.txt",
            EntryKind::Regular,
            "/dir/file.txt",
        )]);
        app.panel_mut(PanelId::Right)
            .set_entries(vec![listing_entry(
                "other.txt",
                EntryKind::Regular,
                "/dir/other.txt",
            )]);
        app.set_viewport(viewport());
        app.set_read_only(true);

        let actions = [
            (Action::CreateFile, "file creation"),
            (Action::CreateDirectory, "directory creation"),
            (Action::Rename, "renaming"),
            (Action::BatchRename, "batch renaming"),
            (Action::Undo, "undo"),
            (Action::Copy, "copying"),
            (Action::Move, "moving"),
            (Action::Delete, "deleting"),
            (Action::Symlink, "symbolic link creation"),
            (Action::Hardlink, "hard link creation"),
            (Action::Chmod, "changing permissions"),
            (Action::Chown, "changing ownership"),
            (Action::Edit, "external editor"),
            (Action::Run, "running executables"),
            (Action::ExtractArchive, "archive extraction"),
            (Action::CreateArchive, "archive creation"),
            (Action::AddToArchive, "adding to archives"),
            (Action::CopyToOtherPanel, "copying"),
            (Action::SynchronizeDirectories, "directory synchronization"),
        ];

        for (action, operation) in actions {
            app.notice = None;
            app.handle_action(action);
            let notice = app.notice().unwrap_or_default();
            assert!(
                notice.contains("Read-only mode:")
                    && notice.contains(operation)
                    && notice.contains("disabled"),
                "action {action:?} notice: {notice:?}"
            );
            assert!(!app.create_dialog_open(), "{action:?} opened create");
            assert!(!app.rename_dialog_open(), "{action:?} opened rename");
            assert!(
                !app.batch_rename_dialog_open(),
                "{action:?} opened batch rename"
            );
            assert!(!app.copy_dialog_open(), "{action:?} opened copy");
            assert!(!app.link_dialog_open(), "{action:?} opened link");
            assert!(
                !app.permission_dialog_open(),
                "{action:?} opened permission"
            );
            assert!(!app.delete_dialog_open(), "{action:?} opened delete");
            assert!(app.take_create_request().is_none());
            assert!(app.take_rename_request().is_none());
            assert!(app.take_batch_rename_request().is_none());
            assert!(app.take_undo_request().is_none());
            assert!(app.take_copy_request().is_none());
            assert!(app.take_move_request().is_none());
            assert!(app.take_copy_to_other_request().is_none());
            assert!(app.take_delete_request().is_none());
            assert!(app.take_link_request().is_none());
            assert!(app.take_permission_request().is_none());
            assert!(app.take_archive_request().is_none());
            assert!(app.take_sync_plan_request().is_none());
            assert!(app.take_open_request().is_none());
            assert_eq!(app.pending_transfer_count(), 0);
            assert!(app.take_listing_requests().is_empty());
        }
    }

    #[derive(Clone)]
    struct CapturedLog(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for CapturedLog {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().expect("log lock").extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for CapturedLog {
        type Writer = CapturedLog;

        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    #[test]
    fn operation_log_emits_copy_failure_without_passwords_or_file_contents() {
        let _log_guard = crate::lock_log_capture();
        let mut app = app_in_directory("/dir");
        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "file.txt",
            EntryKind::Regular,
            "/dir/file.txt",
        )]);
        app.handle_action(Action::Copy);
        type_into_copy(&mut app, "copy.txt");
        app.handle_copy_input(FilterInput::Confirm);
        let request = app.take_copy_request().expect("copy request");

        let buffer = CapturedLog(std::sync::Arc::new(std::sync::Mutex::new(Vec::new())));
        let subscriber = tracing_subscriber::fmt()
            .with_writer(buffer.clone())
            .with_ansi(false)
            .without_time()
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            app.finish_copy(
                &request,
                Err(CoreError::io(
                    "/dir/copy.txt",
                    std::io::Error::other("password=hunter2 content=TOP_SECRET_BODY token=tok_123"),
                )),
            );
        });
        let logged =
            String::from_utf8(buffer.0.lock().expect("log lock").clone()).expect("log is UTF-8");
        assert!(logged.contains("operation=\"copy\""), "log: {logged}");
        assert!(logged.contains("status=\"failed\""), "log: {logged}");
        assert!(logged.contains("/dir/copy.txt"), "log: {logged}");
        assert!(logged.contains("<redacted>"), "log: {logged}");
        for secret in ["hunter2", "TOP_SECRET_BODY", "tok_123"] {
            assert!(!logged.contains(secret), "log leaked {secret}: {logged}");
        }
    }

    const CUSTOM_ACTION_CONFIG: &str = r#"
[[custom_actions.entries]]
id = "file-tool"
label = "File tool"
program = "tool"
args = ["--file", "{path}"]

[[custom_actions.entries]]
id = "dir-tool"
label = "Directory tool"
program = "dtool"

[[context_menus.entries]]
action = "file-tool"
context = "file"

[[context_menus.entries]]
action = "dir-tool"
context = "directory"

[[context_menus.entries]]
action = "file-tool"
context = "panel"
"#;

    fn custom_app(extra: &str) -> App {
        let document = format!("{CUSTOM_ACTION_CONFIG}\n{extra}");
        let config = Config::from_toml_str(&document).expect("custom config is valid");
        let keymap = config.keymap().expect("keymap");
        let mut app = App::with_options(ShellOptions {
            config,
            keymap,
            ..ShellOptions::default()
        });
        app.start_both(Path::new("/base"));
        let _initial = app.take_listing_requests();
        app.set_viewport(viewport());
        app
    }

    fn select_palette_custom_action(app: &mut App, query: &str, id: &str) {
        app.handle_action(Action::CommandPalette);
        for character in query.chars() {
            app.handle_palette_input(PaletteInput::Char(character));
        }
        let selected = app
            .palette()
            .and_then(CommandPalette::selected)
            .expect("custom action matches the query");
        assert_eq!(selected.custom_action_id(), Some(id));
        app.handle_palette_input(PaletteInput::Confirm);
    }

    #[test]
    fn custom_action_from_palette_targets_the_selected_entry() {
        let mut app = custom_app("");
        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "notes.txt",
            EntryKind::Regular,
            "/base/notes.txt",
        )]);

        select_palette_custom_action(&mut app, "file tool", "file-tool");

        assert!(!app.palette_open());
        assert_eq!(
            app.take_open_request(),
            Some(OpenRequest {
                kind: OpenKind::Custom,
                path: PathBuf::from("/base/notes.txt"),
                custom_action: Some("file-tool".to_owned()),
            })
        );
        assert!(app.notice().is_none());
    }

    #[test]
    fn custom_context_menu_items_follow_their_context_and_preserve_defaults() {
        let mut app = custom_app("");
        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "notes.txt",
            EntryKind::Regular,
            "/base/notes.txt",
        )]);

        app.handle_pointer(
            PointerEvent {
                column: 5,
                row: 1,
                kind: PointerKind::ContextMenu,
            },
            viewport(),
        );
        let menu = app.context_menu().expect("file context menu");
        assert!(
            menu.items()
                .iter()
                .any(|item| item.action() == Some(Action::Open))
        );
        assert!(
            menu.items()
                .iter()
                .any(|item| item.action() == Some(Action::FileInfo))
        );
        assert_eq!(
            menu.items()
                .iter()
                .filter_map(CommandItem::custom_action_id)
                .collect::<Vec<_>>(),
            vec!["file-tool"]
        );
        app.handle_action(Action::MoveEnd);
        assert_eq!(
            app.context_menu()
                .and_then(|menu| menu.selected())
                .and_then(CommandItem::custom_action_id),
            Some("file-tool")
        );
        app.handle_action(Action::Open);
        assert!(app.context_menu().is_none());
        assert_eq!(
            app.take_open_request(),
            Some(OpenRequest {
                kind: OpenKind::Custom,
                path: PathBuf::from("/base/notes.txt"),
                custom_action: Some("file-tool".to_owned()),
            })
        );

        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "docs",
            EntryKind::Directory,
            "/base/docs",
        )]);
        app.handle_pointer(
            PointerEvent {
                column: 5,
                row: 1,
                kind: PointerKind::ContextMenu,
            },
            viewport(),
        );
        let menu = app.context_menu().expect("directory context menu");
        assert!(
            menu.items()
                .iter()
                .any(|item| item.action() == Some(Action::ToggleSelection))
        );
        assert_eq!(
            menu.items()
                .iter()
                .filter_map(CommandItem::custom_action_id)
                .collect::<Vec<_>>(),
            vec!["dir-tool"]
        );
        app.handle_action(Action::Cancel);

        app.panel_mut(PanelId::Left).set_entries(Vec::new());
        app.handle_pointer(
            PointerEvent {
                column: 5,
                row: 4,
                kind: PointerKind::ContextMenu,
            },
            viewport(),
        );
        let menu = app.context_menu().expect("panel context menu");
        assert!(
            !menu
                .items()
                .iter()
                .any(|item| item.action() == Some(Action::Open))
        );
        assert!(
            menu.items()
                .iter()
                .any(|item| item.action() == Some(Action::ToggleHidden))
        );
        assert_eq!(
            menu.items()
                .iter()
                .filter_map(CommandItem::custom_action_id)
                .collect::<Vec<_>>(),
            vec!["file-tool"]
        );
        app.handle_action(Action::MoveEnd);
        app.handle_action(Action::Open);
        assert_eq!(
            app.take_open_request(),
            Some(OpenRequest {
                kind: OpenKind::Custom,
                path: PathBuf::from("/base"),
                custom_action: Some("file-tool".to_owned()),
            }),
            "panel context action targets the current directory"
        );
    }

    #[test]
    fn explicit_association_overrides_gio_and_unconfigured_files_keep_the_system_default() {
        let mut app = custom_app(
            r#"
[[associations.entries]]
extension = "TXT"
action = "file-tool"

[[associations.entries]]
extension = "zip"
action = "file-tool"
"#,
        );

        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "notes.txt",
            EntryKind::Regular,
            "/base/notes.txt",
        )]);
        app.handle_action(Action::Open);
        assert_eq!(
            app.take_open_request(),
            Some(OpenRequest {
                kind: OpenKind::Custom,
                path: PathBuf::from("/base/notes.txt"),
                custom_action: Some("file-tool".to_owned()),
            })
        );

        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "document.pdf",
            EntryKind::Regular,
            "/base/document.pdf",
        )]);
        app.handle_action(Action::Open);
        assert_eq!(
            app.take_open_request(),
            Some(OpenRequest {
                kind: OpenKind::System,
                path: PathBuf::from("/base/document.pdf"),
                custom_action: None,
            }),
            "without an explicit association GIO remains the default"
        );

        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "bundle.zip",
            EntryKind::Archive,
            "/base/bundle.zip",
        )]);
        app.handle_action(Action::Open);
        assert_eq!(
            app.take_open_request(),
            Some(OpenRequest {
                kind: OpenKind::Custom,
                path: PathBuf::from("/base/bundle.zip"),
                custom_action: Some("file-tool".to_owned()),
            }),
            "an explicit association also wins over internal archive detection"
        );
    }

    #[test]
    fn custom_actions_are_refused_in_read_only_mode_and_on_remote_panels() {
        let mut app = custom_app("");
        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "notes.txt",
            EntryKind::Regular,
            "/base/notes.txt",
        )]);
        app.set_read_only(true);

        select_palette_custom_action(&mut app, "file tool", "file-tool");
        assert!(app.take_open_request().is_none());
        assert_eq!(
            app.notice(),
            Some("Read-only mode: running custom actions is disabled.")
        );

        app.set_read_only(false);
        app.panel_connections[PanelId::Left.index()] = Some(PanelConnection {
            profile_name: "nas".to_owned(),
            label: "nas".to_owned(),
        });
        select_palette_custom_action(&mut app, "file tool", "file-tool");
        assert!(app.take_open_request().is_none());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Remote entries cannot be passed")),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn unknown_custom_action_and_missing_target_report_honest_notices() {
        let mut app = custom_app("");
        app.queue_custom_action("missing", PathBuf::from("/base/file.txt"));
        assert!(app.take_open_request().is_none());
        assert_eq!(
            app.notice(),
            Some("Custom action 'missing' is not configured.")
        );

        let config = Config::from_toml_str(CUSTOM_ACTION_CONFIG).expect("custom config is valid");
        let keymap = config.keymap().expect("keymap");
        let mut empty = App::with_options(ShellOptions {
            config,
            keymap,
            ..ShellOptions::default()
        });
        select_palette_custom_action(&mut empty, "file tool", "file-tool");
        assert!(empty.take_open_request().is_none());
        assert_eq!(
            empty.notice(),
            Some("There is no entry or directory for this custom action.")
        );
    }

    fn type_command_line(app: &mut App, text: &str) {
        for character in text.chars() {
            assert!(
                app.handle_command_line_input(CommandLineInput::Char(character)),
                "command line must own the keyboard"
            );
        }
    }

    #[test]
    fn command_line_edits_and_cancels_without_executing_or_recording_history() {
        let mut app = app_in_directory("/dir");
        assert!(!app.handle_command_line_input(CommandLineInput::Char('x')));

        app.handle_action(Action::CommandLine);
        assert!(app.command_line_editing());
        type_command_line(&mut app, "echo hi");
        app.handle_command_line_input(CommandLineInput::Backspace);
        app.handle_command_line_input(CommandLineInput::Char('!'));
        assert_eq!(
            app.command_line().map(CommandLine::display_text),
            Some("echo h!".to_owned())
        );

        app.handle_command_line_input(CommandLineInput::Cancel);
        assert!(!app.command_line_editing());
        assert!(app.take_command_request().is_none());
        assert!(app.command_history().is_empty());
        assert!(!app.is_quitting());
        assert!(app.notice().is_none());

        // While the command line owns the keyboard, other panel actions are
        // ignored and Cancel clears the line instead of quitting the app.
        app.handle_action(Action::CommandLine);
        assert!(app.command_line_editing());
        app.handle_action(Action::Delete);
        assert!(!app.delete_dialog_open());
        app.handle_action(Action::Cancel);
        assert!(!app.command_line_editing());
        assert!(!app.is_quitting());
    }

    #[test]
    fn command_line_submits_program_and_arguments_without_a_shell() {
        let temp = tempfile::tempdir().expect("temp dir");
        let mut app = App::new();
        app.panel_mut(PanelId::Left).visit_directory(temp.path());
        let input = "printf '%s\\n' \"a b\" ';$(touch pwned)' * $HOME";
        app.handle_action(Action::CommandLine);
        type_command_line(&mut app, input);
        app.handle_command_line_input(CommandLineInput::Confirm);

        assert!(!app.command_line_editing());
        let request = app.take_command_request().expect("command request");
        assert_eq!(request.working_directory.as_deref(), Some(temp.path()));
        let CommandRequestKind::Program { program, arguments } = request.kind else {
            panic!("expected program request");
        };
        assert_eq!(program, OsString::from("printf"));
        let arguments: Vec<String> = arguments
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            arguments,
            vec!["%s\\n", "a b", ";$(touch pwned)", "*", "$HOME"]
        );
        assert_eq!(
            app.command_history().entries(),
            &[input.as_bytes().to_vec()]
        );
        assert_eq!(
            app.panel(PanelId::Left).history().entries(),
            &[temp.path().to_path_buf()],
            "command history must stay separate from directory history"
        );
        assert!(app.notice().is_none());
    }

    #[test]
    fn command_with_selection_passes_current_path_when_nothing_is_marked() {
        let mut app = app_in_directory("/work dir");
        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "one;$(touch pwned)",
            EntryKind::Regular,
            "/work dir/one;$(touch pwned)",
        )]);

        app.handle_action(Action::RunCommandWithSelection);
        assert!(app.command_line_with_selection());
        type_command_line(&mut app, "processor --input");
        app.handle_command_line_input(CommandLineInput::Confirm);

        let request = app.take_command_request().expect("command request");
        let CommandRequestKind::Program { program, arguments } = request.kind else {
            panic!("expected program request");
        };
        assert_eq!(program, OsString::from("processor"));
        assert_eq!(
            arguments,
            vec![
                OsString::from("--input"),
                OsString::from("/work dir/one;$(touch pwned)"),
            ]
        );
        assert!(!app.command_line_with_selection());
    }

    #[test]
    fn command_with_selection_passes_only_marked_paths_including_non_utf8() {
        let mut app = app_in_directory("/work");
        let raw_path = PathBuf::from(OsString::from_vec(b"/work/raw-\xff.bin".to_vec()));
        let mut raw = PanelEntry::new("raw", EntryKind::Regular);
        raw.path = raw_path.clone();
        app.panel_mut(PanelId::Left).set_entries(vec![
            listing_entry("first", EntryKind::Regular, "/work/first"),
            listing_entry("unmarked", EntryKind::Regular, "/work/unmarked"),
            raw,
        ]);
        app.panel_mut(PanelId::Left).set_cursor(0, true);
        app.panel_mut(PanelId::Left).toggle_mark(true);
        // Entries are displayed in name order: first, raw, unmarked.
        app.panel_mut(PanelId::Left).set_cursor(1, true);
        app.panel_mut(PanelId::Left).toggle_mark(true);

        app.handle_action(Action::RunCommandWithSelection);
        type_command_line(&mut app, "processor");
        app.handle_command_line_input(CommandLineInput::Confirm);

        let request = app.take_command_request().expect("command request");
        let CommandRequestKind::Program { arguments, .. } = request.kind else {
            panic!("expected program request");
        };
        assert_eq!(
            arguments,
            vec![OsString::from("/work/first"), raw_path.into_os_string(),]
        );
    }

    #[test]
    fn command_with_selection_refuses_empty_panels_and_explicit_shells() {
        let mut empty = app_in_directory("/empty");
        empty.handle_action(Action::RunCommandWithSelection);
        assert!(!empty.command_line_editing());
        assert_eq!(
            empty.notice(),
            Some("There is no current or marked entry to pass to the command.")
        );

        let mut app = app_in_directory("/work");
        app.panel_mut(PanelId::Left).set_entries(vec![listing_entry(
            "one",
            EntryKind::Regular,
            "/work/one",
        )]);
        app.handle_action(Action::RunCommandWithSelection);
        type_command_line(&mut app, "!printf selected");
        app.handle_command_line_input(CommandLineInput::Confirm);

        assert!(app.command_line_editing());
        assert!(app.take_command_request().is_none());
        assert!(app.command_history().is_empty());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("leading !"))
        );
    }

    #[test]
    fn command_line_history_arrows_are_independent_of_directory_history() {
        let mut app = app_in_directory("/one");
        for input in ["echo one", "echo two"] {
            app.handle_action(Action::CommandLine);
            type_command_line(&mut app, input);
            app.handle_command_line_input(CommandLineInput::Confirm);
            assert!(app.take_command_request().is_some());
        }

        app.handle_action(Action::CommandLine);
        app.handle_command_line_input(CommandLineInput::HistoryPrevious);
        assert_eq!(
            app.command_line().map(CommandLine::bytes),
            Some(b"echo two".as_slice())
        );
        app.handle_command_line_input(CommandLineInput::HistoryPrevious);
        assert_eq!(
            app.command_line().map(CommandLine::bytes),
            Some(b"echo one".as_slice())
        );
        app.handle_command_line_input(CommandLineInput::HistoryNext);
        assert_eq!(
            app.command_line().map(CommandLine::bytes),
            Some(b"echo two".as_slice())
        );
        app.handle_command_line_input(CommandLineInput::Cancel);

        app.panel_mut(PanelId::Left)
            .visit_directory(Path::new("/two"));
        assert_eq!(
            app.panel(PanelId::Left).history().entries(),
            &[PathBuf::from("/one"), PathBuf::from("/two")]
        );
        assert_eq!(app.command_history().entries().len(), 2);
        assert_eq!(
            app.command_history().entries(),
            &[b"echo one".to_vec(), b"echo two".to_vec()]
        );
    }

    #[test]
    fn command_line_completion_preserves_non_utf8_paths_and_reports_failures() {
        use std::fs;

        let temp = tempfile::tempdir().expect("temp dir");
        let raw_name = OsString::from_vec(b"raw-\xff.txt".to_vec());
        fs::write(temp.path().join(&raw_name), b"x").expect("raw file");
        let mut app = App::new();
        app.panel_mut(PanelId::Left).visit_directory(temp.path());

        app.handle_action(Action::CommandLine);
        type_command_line(&mut app, "cat raw-");
        app.handle_command_line_input(CommandLineInput::Complete);
        assert_eq!(
            app.command_line().map(CommandLine::bytes),
            Some(b"cat raw-\xff.txt".as_slice())
        );
        assert!(app.notice().is_none());
        app.handle_command_line_input(CommandLineInput::Confirm);
        let request = app.take_command_request().expect("command request");
        let CommandRequestKind::Program { arguments, .. } = request.kind else {
            panic!("expected program request");
        };
        assert_eq!(
            arguments[0].as_os_str().as_bytes(),
            raw_name.as_os_str().as_bytes()
        );

        app.handle_action(Action::CommandLine);
        type_command_line(&mut app, "cat missing");
        app.handle_command_line_input(CommandLineInput::Complete);
        assert_eq!(app.notice(), Some("No path completion."));
        assert_eq!(
            app.command_line().map(CommandLine::bytes),
            Some(b"cat missing".as_slice())
        );
        app.handle_command_line_input(CommandLineInput::Cancel);

        fs::write(temp.path().join("report-a.txt"), b"x").expect("a");
        fs::write(temp.path().join("report-b.txt"), b"x").expect("b");
        app.handle_action(Action::CommandLine);
        type_command_line(&mut app, "cat rep");
        app.handle_command_line_input(CommandLineInput::Complete);
        assert_eq!(
            app.command_line().map(CommandLine::bytes),
            Some(b"cat report-".as_slice())
        );
        app.handle_command_line_input(CommandLineInput::Complete);
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Multiple path completions")),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn shell_actions_queue_local_directory_and_refuse_read_only_and_remote_panels() {
        let mut app = app_in_directory("/dir");
        for (action, kind) in [
            (Action::Shell, ShellKind::Default),
            (Action::Bash, ShellKind::Bash),
            (Action::Zsh, ShellKind::Zsh),
            (Action::OpenTerminal, ShellKind::Terminal),
        ] {
            app.handle_action(action);
            assert_eq!(
                app.take_shell_request(),
                Some(ShellRequest {
                    kind,
                    working_directory: PathBuf::from("/dir"),
                }),
                "action {action:?}"
            );
            assert!(app.notice().is_none());
        }

        app.set_read_only(true);
        for (action, operation) in [
            (Action::Shell, "opening a shell"),
            (Action::Bash, "opening Bash"),
            (Action::Zsh, "opening Zsh"),
            (Action::OpenTerminal, "opening a terminal"),
        ] {
            app.notice = None;
            app.handle_action(action);
            let notice = app.notice().expect("read-only notice");
            assert!(
                notice.contains("Read-only mode:")
                    && notice.contains(operation)
                    && notice.contains(READ_ONLY_WARNING),
                "action {action:?} notice: {notice:?}"
            );
            assert!(app.take_shell_request().is_none());
        }

        app.set_read_only(false);
        let mut remote = app_in_directory("/dir");
        remote.panel_connections[PanelId::Left.index()] = Some(PanelConnection {
            profile_name: "nas".to_owned(),
            label: "nas".to_owned(),
        });
        for action in [
            Action::Shell,
            Action::Bash,
            Action::Zsh,
            Action::OpenTerminal,
        ] {
            remote.notice = None;
            remote.handle_action(action);
            assert!(
                remote
                    .notice()
                    .is_some_and(|notice| notice.contains("only available on local panels")),
                "action {action:?} notice: {:?}",
                remote.notice()
            );
            assert!(remote.take_shell_request().is_none());
        }
    }

    #[test]
    fn command_line_invalid_read_only_and_remote_commands_are_refused_clearly() {
        let mut app = app_in_directory("/dir");
        app.handle_action(Action::CommandLine);
        type_command_line(&mut app, "echo 'unterminated");
        app.handle_command_line_input(CommandLineInput::Confirm);
        assert!(app.command_line_editing());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Invalid command")),
            "notice: {:?}",
            app.notice()
        );
        assert!(app.take_command_request().is_none());
        assert!(app.command_history().is_empty());

        app.handle_command_line_input(CommandLineInput::Cancel);
        app.set_read_only(true);
        app.handle_action(Action::CommandLine);
        type_command_line(&mut app, "!echo hi");
        app.handle_command_line_input(CommandLineInput::Confirm);
        assert!(!app.command_line_editing());
        assert!(app.take_command_request().is_none());
        assert!(app.command_history().is_empty());
        let notice = app.notice().expect("refusal notice");
        assert!(notice.contains("Read-only mode"), "notice: {notice}");
        assert!(notice.contains(READ_ONLY_WARNING), "notice: {notice}");

        app.set_read_only(false);
        app.handle_action(Action::CommandLine);
        type_command_line(&mut app, "!echo hi");
        app.handle_command_line_input(CommandLineInput::Confirm);
        let request = app.take_command_request().expect("shell request");
        assert_eq!(
            request.kind,
            CommandRequestKind::Shell {
                script: OsString::from("echo hi"),
            }
        );

        let mut remote = app_in_directory("/dir");
        remote.panel_connections[PanelId::Left.index()] = Some(PanelConnection {
            profile_name: "nas".to_owned(),
            label: "nas".to_owned(),
        });
        remote.handle_action(Action::CommandLine);
        assert!(!remote.command_line_editing());
        assert!(
            remote
                .notice()
                .is_some_and(|notice| notice.contains("only available on local panels")),
            "notice: {:?}",
            remote.notice()
        );
    }
}
