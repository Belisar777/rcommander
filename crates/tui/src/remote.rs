//! Remote connection profiles and per-panel backend routing
//! (features 108–110, 113, 120–124, 128, 129).
//!
//! [`PanelBackends`] owns the local backend and every connected remote
//! backend. Each panel is assigned either the local backend or a connected
//! profile; the event loop routes listings and synchronous operations through
//! the assigned backend. Cross-backend copies and moves are handed to the
//! background transfer worker instead.
//!
//! [`ProfileConnector`] isolates the connection step so the TUI event loop can
//! be tested with in-memory fake backends. Production uses
//! [`SystemProfileConnector`], which resolves profiles through
//! `rcommander-fs-remote` and the system Secret Service keyring. Error
//! messages never contain passwords.

use std::collections::BTreeMap;
use std::sync::Arc;

use rcommander_config::ConnectionProfile;
use rcommander_core::ReadOnlyBackend;
use rcommander_core::backend::FileBackend;
use rcommander_fs_remote::{SystemKeyring, connect_profile};

use crate::panel::PanelId;

/// Opens a connection profile and returns the connected backend.
///
/// Implementations must return safe error messages that never include a
/// password or token.
pub trait ProfileConnector: Send + Sync {
    /// Connects `profile` and returns a shared backend handle.
    fn connect(&self, profile: &ConnectionProfile) -> Result<Arc<dyn FileBackend>, String>;
}

/// Production connector using the system keyring for passwords.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemProfileConnector;

impl ProfileConnector for SystemProfileConnector {
    fn connect(&self, profile: &ConnectionProfile) -> Result<Arc<dyn FileBackend>, String> {
        // `connect_profile` resolves the profile (including the keyring lookup
        // for FTP/FTPS/SMB) and opens the connection. Errors never include
        // passwords.
        let keyring = SystemKeyring::new();
        connect_profile(profile, &keyring)
            .map(Arc::from)
            .map_err(|error| error.to_string())
    }
}

/// Source of one backend per panel.
///
/// The blanket implementation for concrete [`FileBackend`] values keeps the
/// event-loop helpers usable in single-backend unit tests. [`PanelBackends`]
/// overrides it with real per-panel selection.
pub trait BackendRouter {
    /// Backend handling listing and operations for `panel`.
    fn backend_for(&self, panel: PanelId) -> &dyn FileBackend;

    /// True when both panels use the same backend instance.
    fn same_backend(&self, _left: PanelId, _right: PanelId) -> bool {
        true
    }

    /// Shared backend handle for cross-backend transfers.
    fn backend_arc(&self, _panel: PanelId) -> Option<Arc<dyn FileBackend>> {
        None
    }
}

impl<T: FileBackend> BackendRouter for T {
    fn backend_for(&self, _panel: PanelId) -> &dyn FileBackend {
        self
    }
}

/// Local and connected remote backends assigned to the two panels.
///
/// In read-only mode the router exposes [`ReadOnlyBackend`] wrappers for both
/// panels and for cross-backend transfers, so a missed UI guard still cannot
/// write through the backend layer.
pub struct PanelBackends {
    local: Arc<dyn FileBackend>,
    base_panels: [Arc<dyn FileBackend>; 2],
    panels: [Arc<dyn FileBackend>; 2],
    profiles: [Option<String>; 2],
    connected: BTreeMap<String, Arc<dyn FileBackend>>,
    read_only: bool,
}

impl std::fmt::Debug for PanelBackends {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PanelBackends")
            .field("profiles", &self.profiles)
            .field("connected", &self.connected.keys().collect::<Vec<_>>())
            .field("read_only", &self.read_only)
            .finish_non_exhaustive()
    }
}

impl PanelBackends {
    /// Starts both panels on the local backend.
    #[must_use]
    pub fn new(local: Arc<dyn FileBackend>) -> Self {
        Self {
            base_panels: [Arc::clone(&local), Arc::clone(&local)],
            panels: [Arc::clone(&local), Arc::clone(&local)],
            local,
            profiles: [None, None],
            connected: BTreeMap::new(),
            read_only: false,
        }
    }

    /// Enables or disables read-only backend wrappers for both panels.
    pub fn set_read_only(&mut self, read_only: bool) {
        if self.read_only == read_only {
            return;
        }
        self.read_only = read_only;
        self.panels = [
            self.wrap_backend(Arc::clone(&self.base_panels[0])),
            self.wrap_backend(Arc::clone(&self.base_panels[1])),
        ];
    }

    /// True when panels receive [`ReadOnlyBackend`] wrappers.
    #[must_use]
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    fn wrap_backend(&self, backend: Arc<dyn FileBackend>) -> Arc<dyn FileBackend> {
        if self.read_only {
            Arc::new(ReadOnlyBackend::new(backend))
        } else {
            backend
        }
    }

    /// Local backend used by panels that are not connected remotely.
    #[must_use]
    pub fn local(&self) -> &Arc<dyn FileBackend> {
        &self.local
    }

    /// Returns an already connected backend for a profile name.
    #[must_use]
    pub fn connected(&self, profile: &str) -> Option<Arc<dyn FileBackend>> {
        self.connected.get(profile).cloned()
    }

    /// Assigns `backend` to `panel` and remembers it for reuse by name.
    pub fn connect(&mut self, panel: PanelId, profile: &str, backend: Arc<dyn FileBackend>) {
        self.connected
            .insert(profile.to_owned(), Arc::clone(&backend));
        self.base_panels[panel.index()] = Arc::clone(&backend);
        self.panels[panel.index()] = self.wrap_backend(backend);
        self.profiles[panel.index()] = Some(profile.to_owned());
    }

    /// Returns the profile name assigned to `panel`, or `None` for local.
    #[must_use]
    pub fn profile(&self, panel: PanelId) -> Option<&str> {
        self.profiles[panel.index()].as_deref()
    }

    /// Shared backend handle for `panel`.
    #[must_use]
    pub fn backend_arc(&self, panel: PanelId) -> Arc<dyn FileBackend> {
        Arc::clone(&self.panels[panel.index()])
    }
}

impl BackendRouter for PanelBackends {
    fn backend_for(&self, panel: PanelId) -> &dyn FileBackend {
        self.panels[panel.index()].as_ref()
    }

    fn same_backend(&self, left: PanelId, right: PanelId) -> bool {
        Arc::ptr_eq(
            &self.base_panels[left.index()],
            &self.base_panels[right.index()],
        )
    }

    fn backend_arc(&self, panel: PanelId) -> Option<Arc<dyn FileBackend>> {
        Some(Arc::clone(&self.panels[panel.index()]))
    }
}

/// Test-only loopback remote backend rooted at a temporary directory.
///
/// Remote paths are absolute (`/name`) and mapped below the temporary root,
/// so tests exercise real file I/O and the production transfer worker without
/// any network server, real user directory or secret.
#[cfg(test)]
pub(crate) struct FakeRemoteBackend {
    root: std::path::PathBuf,
    inner: rcommander_fs_local::LocalBackend,
    capabilities: rcommander_core::backend::Capabilities,
    read_gate: Option<ReadGate>,
    fail_reads: bool,
}

#[cfg(test)]
impl std::fmt::Debug for FakeRemoteBackend {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("FakeRemoteBackend")
            .field("root", &self.root)
            .field("capabilities", &self.capabilities)
            .field("fail_reads", &self.fail_reads)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
impl FakeRemoteBackend {
    pub(crate) fn new(root: impl Into<std::path::PathBuf>) -> Self {
        Self {
            root: root.into(),
            inner: rcommander_fs_local::LocalBackend::new(),
            capabilities: rcommander_core::backend::Capabilities::default(),
            read_gate: None,
            fail_reads: false,
        }
    }

    pub(crate) fn with_capabilities(
        mut self,
        capabilities: rcommander_core::backend::Capabilities,
    ) -> Self {
        self.capabilities = capabilities;
        self
    }

    pub(crate) fn with_read_gate(mut self, gate: ReadGate) -> Self {
        self.read_gate = Some(gate);
        self
    }

    pub(crate) fn with_read_failure(mut self) -> Self {
        self.fail_reads = true;
        self
    }

    fn local(&self, remote: &std::path::Path) -> std::path::PathBuf {
        let relative = remote.strip_prefix("/").unwrap_or(remote);
        if relative.as_os_str().is_empty() {
            self.root.clone()
        } else {
            self.root.join(relative)
        }
    }

    fn remote(&self, local: &std::path::Path) -> std::path::PathBuf {
        let relative = local.strip_prefix(&self.root).unwrap_or(local);
        if relative.as_os_str().is_empty() {
            std::path::PathBuf::from("/")
        } else {
            std::path::PathBuf::from("/").join(relative)
        }
    }
}

/// Gate used by tests to hold a remote read until cancellation is requested.
#[cfg(test)]
#[derive(Debug, Clone)]
pub(crate) struct ReadGate {
    entered: Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
    release: Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
}

#[cfg(test)]
impl ReadGate {
    pub(crate) fn new() -> Self {
        Self {
            entered: Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new())),
            release: Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new())),
        }
    }

    pub(crate) fn wait_until_entered(&self) -> bool {
        let (lock, condvar) = &*self.entered;
        let entered = lock.lock().expect("entered lock");
        let (entered, _) = condvar
            .wait_timeout_while(entered, std::time::Duration::from_secs(5), |entered| {
                !*entered
            })
            .expect("entered wait");
        *entered
    }

    pub(crate) fn release(&self) {
        let (lock, condvar) = &*self.release;
        *lock.lock().expect("release lock") = true;
        condvar.notify_all();
    }

    fn block(&self) {
        let (lock, condvar) = &*self.entered;
        *lock.lock().expect("entered lock") = true;
        condvar.notify_all();
        let (lock, condvar) = &*self.release;
        let mut released = lock.lock().expect("release lock");
        while !*released {
            released = condvar.wait(released).expect("release wait");
        }
    }
}

#[cfg(test)]
impl FileBackend for FakeRemoteBackend {
    fn capabilities(&self) -> rcommander_core::backend::Capabilities {
        self.capabilities
    }

    fn list(
        &self,
        directory: &std::path::Path,
    ) -> rcommander_core::Result<Vec<rcommander_core::FileEntry>> {
        let entries = self.inner.list(&self.local(directory))?;
        Ok(entries
            .into_iter()
            .map(|mut entry| {
                entry.path = directory.join(&entry.name);
                entry
            })
            .collect())
    }

    fn stat(&self, path: &std::path::Path) -> rcommander_core::Result<rcommander_core::FileEntry> {
        let mut entry = self.inner.stat(&self.local(path))?;
        entry.path = path.to_path_buf();
        Ok(entry)
    }

    fn create_dir(
        &self,
        parent: &std::path::Path,
        name: &std::ffi::OsStr,
    ) -> rcommander_core::Result<std::path::PathBuf> {
        self.inner
            .create_dir(&self.local(parent), name)
            .map(|path| self.remote(&path))
    }

    fn create_file(
        &self,
        parent: &std::path::Path,
        name: &std::ffi::OsStr,
    ) -> rcommander_core::Result<std::path::PathBuf> {
        self.inner
            .create_file(&self.local(parent), name)
            .map(|path| self.remote(&path))
    }

    fn read_file(&self, path: &std::path::Path) -> rcommander_core::Result<Vec<u8>> {
        if let Some(gate) = self.read_gate.as_ref() {
            gate.block();
        }
        if self.fail_reads {
            return Err(rcommander_core::CoreError::io(
                path,
                std::io::Error::new(std::io::ErrorKind::PermissionDenied, "simulated denial"),
            ));
        }
        self.inner.read_file(&self.local(path))
    }

    fn write_file(
        &self,
        parent: &std::path::Path,
        name: &std::ffi::OsStr,
        content: &[u8],
        replace: bool,
    ) -> rcommander_core::Result<std::path::PathBuf> {
        self.inner
            .write_file(&self.local(parent), name, content, replace)
            .map(|path| self.remote(&path))
    }

    fn rename(
        &self,
        source: &std::path::Path,
        new_name: &std::ffi::OsStr,
        replace: bool,
    ) -> rcommander_core::Result<std::path::PathBuf> {
        self.inner
            .rename(&self.local(source), new_name, replace)
            .map(|path| self.remote(&path))
    }

    fn copy(
        &self,
        source: &std::path::Path,
        parent: &std::path::Path,
        name: &std::ffi::OsStr,
        replace: bool,
    ) -> rcommander_core::Result<std::path::PathBuf> {
        self.inner
            .copy(&self.local(source), &self.local(parent), name, replace)
            .map(|path| self.remote(&path))
    }

    fn move_entry(
        &self,
        source: &std::path::Path,
        parent: &std::path::Path,
        name: &std::ffi::OsStr,
        replace: bool,
    ) -> rcommander_core::Result<std::path::PathBuf> {
        self.inner
            .move_entry(&self.local(source), &self.local(parent), name, replace)
            .map(|path| self.remote(&path))
    }

    fn remove_entry(&self, path: &std::path::Path, recursive: bool) -> rcommander_core::Result<()> {
        self.inner.remove_entry(&self.local(path), recursive)
    }

    fn create_symlink(
        &self,
        target: &std::path::Path,
        parent: &std::path::Path,
        name: &std::ffi::OsStr,
        allow_dangling: bool,
    ) -> rcommander_core::Result<std::path::PathBuf> {
        let local_target = if target.is_absolute() {
            self.local(target)
        } else {
            target.to_path_buf()
        };
        self.inner
            .create_symlink(&local_target, &self.local(parent), name, allow_dangling)
            .map(|path| self.remote(&path))
    }

    fn create_hardlink(
        &self,
        source: &std::path::Path,
        parent: &std::path::Path,
        name: &std::ffi::OsStr,
    ) -> rcommander_core::Result<std::path::PathBuf> {
        self.inner
            .create_hardlink(&self.local(source), &self.local(parent), name)
            .map(|path| self.remote(&path))
    }

    fn chmod(&self, path: &std::path::Path, mode: u32) -> rcommander_core::Result<()> {
        self.inner.chmod(&self.local(path), mode)
    }

    fn chown(&self, path: &std::path::Path, uid: u32, gid: u32) -> rcommander_core::Result<()> {
        self.inner.chown(&self.local(path), uid, gid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rcommander_core::backend::Capabilities;
    use rcommander_fs_local::LocalBackend;

    #[test]
    fn panel_backends_route_assignments_and_cross_backend_checks() {
        let local: Arc<dyn FileBackend> = Arc::new(LocalBackend::new());
        let mut backends = PanelBackends::new(Arc::clone(&local));
        assert!(backends.same_backend(PanelId::Left, PanelId::Right));
        assert_eq!(backends.profile(PanelId::Left), None);
        assert_eq!(
            backends.backend_arc(PanelId::Left).capabilities(),
            local.capabilities()
        );

        let remote: Arc<dyn FileBackend> = Arc::new(RemoteStub);
        backends.connect(PanelId::Right, "nas", Arc::clone(&remote));
        assert_eq!(backends.profile(PanelId::Right), Some("nas"));
        assert!(!backends.same_backend(PanelId::Left, PanelId::Right));
        assert!(Arc::ptr_eq(
            &backends.connected("nas").expect("connected profile"),
            &remote
        ));
        assert!(!backends.backend_for(PanelId::Right).capabilities().symlink);
    }

    #[derive(Debug)]
    struct RemoteStub;

    impl FileBackend for RemoteStub {
        fn capabilities(&self) -> Capabilities {
            Capabilities {
                streaming: true,
                ..Capabilities::default()
            }
        }

        fn list(
            &self,
            _directory: &std::path::Path,
        ) -> rcommander_core::Result<Vec<rcommander_core::FileEntry>> {
            Ok(Vec::new())
        }

        fn stat(
            &self,
            path: &std::path::Path,
        ) -> rcommander_core::Result<rcommander_core::FileEntry> {
            Err(rcommander_core::CoreError::Unsupported {
                operation: format!("stat {}", path.display()),
            })
        }

        fn create_dir(
            &self,
            _parent: &std::path::Path,
            _name: &std::ffi::OsStr,
        ) -> rcommander_core::Result<std::path::PathBuf> {
            unsupported("create_dir")
        }

        fn create_file(
            &self,
            _parent: &std::path::Path,
            _name: &std::ffi::OsStr,
        ) -> rcommander_core::Result<std::path::PathBuf> {
            unsupported("create_file")
        }

        fn read_file(&self, _path: &std::path::Path) -> rcommander_core::Result<Vec<u8>> {
            unsupported("read_file")
        }

        fn write_file(
            &self,
            _parent: &std::path::Path,
            _name: &std::ffi::OsStr,
            _content: &[u8],
            _replace: bool,
        ) -> rcommander_core::Result<std::path::PathBuf> {
            unsupported("write_file")
        }

        fn rename(
            &self,
            _source: &std::path::Path,
            _new_name: &std::ffi::OsStr,
            _replace: bool,
        ) -> rcommander_core::Result<std::path::PathBuf> {
            unsupported("rename")
        }

        fn copy(
            &self,
            _source: &std::path::Path,
            _parent: &std::path::Path,
            _name: &std::ffi::OsStr,
            _replace: bool,
        ) -> rcommander_core::Result<std::path::PathBuf> {
            unsupported("copy")
        }

        fn move_entry(
            &self,
            _source: &std::path::Path,
            _parent: &std::path::Path,
            _name: &std::ffi::OsStr,
            _replace: bool,
        ) -> rcommander_core::Result<std::path::PathBuf> {
            unsupported("move_entry")
        }

        fn remove_entry(
            &self,
            _path: &std::path::Path,
            _recursive: bool,
        ) -> rcommander_core::Result<()> {
            unsupported("remove_entry")
        }

        fn create_symlink(
            &self,
            _target: &std::path::Path,
            _parent: &std::path::Path,
            _name: &std::ffi::OsStr,
            _allow_dangling: bool,
        ) -> rcommander_core::Result<std::path::PathBuf> {
            unsupported("create_symlink")
        }

        fn create_hardlink(
            &self,
            _source: &std::path::Path,
            _parent: &std::path::Path,
            _name: &std::ffi::OsStr,
        ) -> rcommander_core::Result<std::path::PathBuf> {
            unsupported("create_hardlink")
        }

        fn chmod(&self, _path: &std::path::Path, _mode: u32) -> rcommander_core::Result<()> {
            unsupported("chmod")
        }

        fn chown(
            &self,
            _path: &std::path::Path,
            _uid: u32,
            _gid: u32,
        ) -> rcommander_core::Result<()> {
            unsupported("chown")
        }
    }

    fn unsupported<T>(operation: &str) -> rcommander_core::Result<T> {
        Err(rcommander_core::CoreError::Unsupported {
            operation: operation.to_owned(),
        })
    }
    #[test]
    fn read_only_wrappers_refuse_writes_for_local_and_connected_backends() {
        let temp = tempfile::tempdir().expect("temp dir");
        let local: Arc<dyn FileBackend> = Arc::new(rcommander_fs_local::LocalBackend::new());
        let mut backends = PanelBackends::new(local);
        let remote: Arc<dyn FileBackend> = Arc::new(rcommander_fs_local::LocalBackend::new());
        backends.connect(PanelId::Right, "nas", Arc::clone(&remote));
        assert!(!backends.is_read_only());

        backends.set_read_only(true);
        assert!(backends.is_read_only());
        assert!(!backends.same_backend(PanelId::Left, PanelId::Right));
        for panel in PanelId::ALL {
            assert!(matches!(
                backends
                    .backend_for(panel)
                    .list(temp.path()),
                Ok(entries) if entries.is_empty()
            ));
            let error = backends
                .backend_for(panel)
                .create_dir(temp.path(), std::ffi::OsStr::new("blocked"))
                .expect_err("read-only wrapper must refuse create_dir");
            assert!(
                matches!(error, rcommander_core::CoreError::ReadOnly { .. }),
                "unexpected error: {error:?}"
            );
            let error = backends
                .backend_arc(panel)
                .remove_entry(&temp.path().join("missing"), false)
                .expect_err("read-only wrapper must refuse remove_entry");
            assert!(
                matches!(error, rcommander_core::CoreError::ReadOnly { .. }),
                "unexpected error: {error:?}"
            );
        }
        assert!(!temp.path().join("blocked").exists());

        // A connection established while read-only is wrapped as well.
        let late: Arc<dyn FileBackend> = Arc::new(rcommander_fs_local::LocalBackend::new());
        backends.connect(PanelId::Left, "late", late);
        let error = backends
            .backend_for(PanelId::Left)
            .create_file(temp.path(), std::ffi::OsStr::new("late.txt"))
            .expect_err("late connection must inherit read-only");
        assert!(matches!(error, rcommander_core::CoreError::ReadOnly { .. }));
        assert!(!temp.path().join("late.txt").exists());

        backends.set_read_only(false);
        backends
            .backend_for(PanelId::Left)
            .create_dir(temp.path(), std::ffi::OsStr::new("allowed"))
            .expect("writes resume when read-only is disabled");
        assert!(temp.path().join("allowed").is_dir());
    }
}
