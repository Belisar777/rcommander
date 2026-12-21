//! In-process FTP/FTPS test server used by the offline backend tests.
//!
//! The server speaks a small subset of RFC 959/3659 over loopback and keeps
//! its filesystem in memory. It is intentionally test-only and never used by
//! production code.

use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};

#[derive(Debug, Clone)]
enum Node {
    File(Vec<u8>),
    Dir,
}

#[derive(Debug)]
struct ServerState {
    entries: BTreeMap<String, Node>,
    expected_user: String,
    expected_password: String,
    disable_mlsx: bool,
    fail_stor: bool,
    commands: Vec<String>,
}

impl ServerState {
    fn new(user: &str, password: &str) -> Self {
        let mut entries = BTreeMap::new();
        entries.insert("/".to_owned(), Node::Dir);
        Self {
            entries,
            expected_user: user.to_owned(),
            expected_password: password.to_owned(),
            disable_mlsx: false,
            fail_stor: false,
            commands: Vec::new(),
        }
    }

    fn normalize(&self, raw: &str) -> Option<String> {
        let raw = raw.trim();
        let raw = if raw.is_empty() { "/" } else { raw };
        if !raw.starts_with('/') {
            return None;
        }
        let mut parts = Vec::new();
        for part in raw.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    parts.pop();
                }
                other => parts.push(other),
            }
        }
        if parts.is_empty() {
            Some("/".to_owned())
        } else {
            Some(format!("/{}", parts.join("/")))
        }
    }

    fn parent(path: &str) -> Option<String> {
        if path == "/" {
            return None;
        }
        let index = path.rfind('/')?;
        if index == 0 {
            Some("/".to_owned())
        } else {
            Some(path[..index].to_owned())
        }
    }

    fn name(path: &str) -> &str {
        path.rsplit('/').next().unwrap_or(path)
    }

    fn add_dir(&mut self, path: &str) {
        let path = self.normalize(path).expect("valid path");
        let mut current = String::new();
        for part in path.split('/').filter(|part| !part.is_empty()) {
            current.push('/');
            current.push_str(part);
            self.entries.entry(current.clone()).or_insert(Node::Dir);
        }
        if path == "/" {
            self.entries.insert("/".to_owned(), Node::Dir);
        }
    }

    fn add_file(&mut self, path: &str, content: &[u8]) {
        let path = self.normalize(path).expect("valid path");
        if let Some(parent) = Self::parent(&path) {
            self.add_dir(&parent);
        }
        self.entries.insert(path, Node::File(content.to_vec()));
    }

    fn get(&self, path: &str) -> Option<&Node> {
        self.entries.get(path)
    }

    fn children(&self, directory: &str) -> Vec<(String, Node)> {
        let prefix = if directory == "/" {
            "/".to_owned()
        } else {
            format!("{directory}/")
        };
        self.entries
            .iter()
            .filter_map(|(path, node)| {
                if path == directory {
                    return None;
                }
                let rest = path.strip_prefix(&prefix)?;
                if rest.is_empty() || rest.contains('/') {
                    return None;
                }
                Some((rest.to_owned(), node.clone()))
            })
            .collect()
    }

    fn facts(path: &str, node: &Node) -> String {
        let name = Self::name(path);
        match node {
            Node::Dir => format!(
                "type=dir;modify=20240101120000;unix.mode=0755;unix.uid=1000;unix.gid=1000; {name}"
            ),
            Node::File(content) => format!(
                "type=file;size={};modify=20240101120000;unix.mode=0644;unix.uid=1000;unix.gid=1000; {name}",
                content.len()
            ),
        }
    }

    fn list_line(path: &str, node: &Node) -> String {
        let name = Self::name(path);
        match node {
            Node::Dir => {
                format!("drwxr-xr-x 1 1000 1000 0 Jan 01 12:00 {name}")
            }
            Node::File(content) => {
                format!(
                    "-rw-r--r-- 1 1000 1000 {} Jan 01 12:00 {name}",
                    content.len()
                )
            }
        }
    }

    fn remove_tree(&mut self, path: &str) {
        let prefix = format!("{path}/");
        self.entries
            .retain(|candidate, _| candidate != path && !candidate.starts_with(&prefix));
    }

    fn rename(&mut self, from: &str, to: &str) {
        if !self.entries.contains_key(from) {
            return;
        }
        self.remove_tree(to);
        if let Some(node) = self.entries.remove(from) {
            if matches!(node, Node::Dir) {
                let prefix = format!("{from}/");
                let moved = self
                    .entries
                    .iter()
                    .filter(|(path, _)| path.starts_with(&prefix))
                    .map(|(path, node)| (path.clone(), node.clone()))
                    .collect::<Vec<_>>();
                for (path, child) in moved {
                    self.entries.remove(&path);
                    let suffix = &path[prefix.len()..];
                    self.entries.insert(format!("{to}/{suffix}"), child);
                }
            }
            self.entries.insert(to.to_owned(), node);
        }
    }
}

/// Handle to a running in-process FTP server.
pub(crate) struct TestFtpServer {
    addr: SocketAddr,
    state: Arc<Mutex<ServerState>>,
    shutdown: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for TestFtpServer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TestFtpServer")
            .field("addr", &self.addr)
            .finish()
    }
}

impl TestFtpServer {
    /// Starts a plain FTP server on an ephemeral loopback port.
    pub(crate) fn start_plain(user: &str, password: &str) -> Self {
        Self::start(user, password, None)
    }

    /// Starts an explicit-FTPS server using the supplied DER certificate/key.
    pub(crate) fn start_secure(
        user: &str,
        password: &str,
        cert_der: Vec<u8>,
        key_der: Vec<u8>,
    ) -> Self {
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_der));
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("protocol versions")
            .with_no_client_auth()
            .with_single_cert(vec![rustls::pki_types::CertificateDer::from(cert_der)], key)
            .expect("server certificate");
        Self::start(user, password, Some(Arc::new(config)))
    }

    fn start(user: &str, password: &str, tls: Option<Arc<ServerConfig>>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind FTP test server");
        listener
            .set_nonblocking(true)
            .expect("nonblocking listener");
        let addr = listener.local_addr().expect("server address");
        let state = Arc::new(Mutex::new(ServerState::new(user, password)));
        let shutdown = Arc::new(AtomicBool::new(false));
        let thread_state = Arc::clone(&state);
        let thread_shutdown = Arc::clone(&shutdown);
        let handle = thread::spawn(move || {
            let mut connections = Vec::new();
            while !thread_shutdown.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        if thread_shutdown.load(Ordering::SeqCst) {
                            break;
                        }
                        let connection_state = Arc::clone(&thread_state);
                        let connection_shutdown = Arc::clone(&thread_shutdown);
                        let connection_tls = tls.clone();
                        connections.push(thread::spawn(move || {
                            let _ = handle_connection(
                                stream,
                                &connection_state,
                                connection_tls.as_ref(),
                                &connection_shutdown,
                            );
                        }));
                    }
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            }
            for connection in connections {
                let _ = connection.join();
            }
        });
        Self {
            addr,
            state,
            shutdown,
            handle: Some(handle),
        }
    }

    pub(crate) fn port(&self) -> u16 {
        self.addr.port()
    }

    pub(crate) fn add_dir(&self, path: &str) {
        self.state.lock().expect("state").add_dir(path);
    }

    pub(crate) fn add_file(&self, path: &str, content: &[u8]) {
        self.state.lock().expect("state").add_file(path, content);
    }

    pub(crate) fn file(&self, path: &str) -> Option<Vec<u8>> {
        let state = self.state.lock().expect("state");
        match state.get(path) {
            Some(Node::File(content)) => Some(content.clone()),
            _ => None,
        }
    }

    pub(crate) fn exists(&self, path: &str) -> bool {
        self.state.lock().expect("state").get(path).is_some()
    }

    pub(crate) fn is_dir(&self, path: &str) -> bool {
        matches!(self.state.lock().expect("state").get(path), Some(Node::Dir))
    }

    pub(crate) fn names(&self, directory: &str) -> Vec<String> {
        let state = self.state.lock().expect("state");
        let mut names = state
            .children(directory)
            .into_iter()
            .map(|(name, _)| name)
            .collect::<Vec<_>>();
        names.sort();
        names
    }

    pub(crate) fn commands(&self) -> Vec<String> {
        self.state.lock().expect("state").commands.clone()
    }

    pub(crate) fn set_disable_mlsx(&self, disable: bool) {
        self.state.lock().expect("state").disable_mlsx = disable;
    }

    pub(crate) fn set_fail_stor(&self, fail: bool) {
        self.state.lock().expect("state").fail_stor = fail;
    }
}

impl Drop for TestFtpServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        // Wake the accept loop so the server thread can observe shutdown.
        let _ = TcpStream::connect(self.addr);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

trait ReadWrite: Read + Write {}
impl<T: Read + Write> ReadWrite for T {}

fn handle_connection(
    stream: TcpStream,
    state: &Arc<Mutex<ServerState>>,
    tls: Option<&Arc<ServerConfig>>,
    shutdown: &AtomicBool,
) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_millis(250)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(stream);
    write!(reader.get_mut(), "220 Test FTP server ready\r\n")?;
    reader.get_mut().flush()?;

    if let Some(config) = tls {
        loop {
            let Some(command) = read_command_line(&mut reader, shutdown)? else {
                return Ok(());
            };
            record_command(state, &command);
            if command.eq_ignore_ascii_case("AUTH TLS") {
                write!(reader.get_mut(), "234 AUTH TLS OK\r\n")?;
                reader.get_mut().flush()?;
                let tcp = reader.into_inner();
                let connection = ServerConnection::new(Arc::clone(config))
                    .map_err(|error| io::Error::other(error.to_string()))?;
                let tls_stream = StreamOwned::new(connection, tcp);
                return run_session(BufReader::new(tls_stream), state, Some(config), shutdown);
            }
            if command.eq_ignore_ascii_case("QUIT") {
                write!(reader.get_mut(), "221 Closing\r\n")?;
                reader.get_mut().flush()?;
                return Ok(());
            }
            write!(reader.get_mut(), "530 TLS required; use AUTH TLS first\r\n")?;
            reader.get_mut().flush()?;
        }
    }

    run_session(reader, state, None, shutdown)
}

fn read_command_line<S: BufRead>(
    reader: &mut S,
    shutdown: &AtomicBool,
) -> io::Result<Option<String>> {
    let mut line = String::new();
    loop {
        match reader.read_line(&mut line) {
            Ok(0) => return Ok(None),
            Ok(_) => {
                return Ok(Some(line.trim_end_matches(['\r', '\n']).to_owned()));
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) =>
            {
                if shutdown.load(Ordering::SeqCst) {
                    return Ok(None);
                }
            }
            Err(error) => return Err(error),
        }
    }
}

fn record_command(state: &Arc<Mutex<ServerState>>, command: &str) {
    let mut state = state.lock().expect("state");
    let recorded = if command
        .as_bytes()
        .get(..4)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"PASS"))
    {
        "PASS <redacted>".to_owned()
    } else {
        command.to_owned()
    };
    state.commands.push(recorded);
}

fn respond<W: Write>(writer: &mut W, code: u16, text: &str) -> io::Result<()> {
    write!(writer, "{code} {text}\r\n")?;
    writer.flush()
}

fn run_session<S: Read + Write>(
    mut reader: BufReader<S>,
    state: &Arc<Mutex<ServerState>>,
    tls: Option<&Arc<ServerConfig>>,
    shutdown: &AtomicBool,
) -> io::Result<()> {
    let mut logged_in = false;
    let mut pending_user: Option<String> = None;
    let mut passive: Option<TcpListener> = None;
    let mut rename_from: Option<String> = None;

    loop {
        let Some(command) = read_command_line(&mut reader, shutdown)? else {
            return Ok(());
        };
        if command.is_empty() {
            continue;
        }
        record_command(state, &command);

        let (verb, argument) = match command.split_once(' ') {
            Some((verb, argument)) => (verb.to_ascii_uppercase(), argument.to_owned()),
            None => (command.to_ascii_uppercase(), String::new()),
        };

        match verb.as_str() {
            "USER" => {
                pending_user = Some(argument);
                respond(reader.get_mut(), 331, "User name okay, need password")?;
            }
            "PASS" => {
                let state = state.lock().expect("state");
                if pending_user.as_deref() == Some(state.expected_user.as_str())
                    && argument == state.expected_password
                {
                    drop(state);
                    logged_in = true;
                    respond(reader.get_mut(), 230, "Logged in")?;
                } else {
                    drop(state);
                    logged_in = false;
                    respond(reader.get_mut(), 530, "Login incorrect")?;
                }
            }
            "QUIT" => {
                respond(reader.get_mut(), 221, "Closing")?;
                return Ok(());
            }
            "SYST" => respond(reader.get_mut(), 215, "UNIX Type: L8")?,
            "FEAT" => {
                write!(
                    reader.get_mut(),
                    "211-Features:\r\n MLST type*;size*;modify*;unix.mode*;\r\n MLSD\r\n211 End\r\n"
                )?;
                reader.get_mut().flush()?;
            }
            "AUTH" => respond(reader.get_mut(), 502, "Command not implemented")?,
            "NOOP" => respond(reader.get_mut(), 200, "Okay")?,
            "PBSZ" | "PROT" => respond(reader.get_mut(), 200, "Okay")?,
            _ if !logged_in => {
                respond(reader.get_mut(), 530, "Not logged in")?;
            }
            "TYPE" => respond(reader.get_mut(), 200, "Type set")?,
            "PWD" | "XPWD" => respond(reader.get_mut(), 257, "\"/\" is current directory")?,
            "CWD" | "XCWD" => {
                let state = state.lock().expect("state");
                let path = state.normalize(&argument);
                let exists = path
                    .as_deref()
                    .is_some_and(|path| matches!(state.get(path), Some(Node::Dir)));
                drop(state);
                if exists {
                    respond(reader.get_mut(), 250, "Directory changed")?;
                } else {
                    respond(reader.get_mut(), 550, "No such file or directory")?;
                }
            }
            "PASV" => {
                let listener = TcpListener::bind("127.0.0.1:0")?;
                listener.set_nonblocking(true)?;
                let port = listener.local_addr()?.port();
                passive = Some(listener);
                let high = port / 256;
                let low = port % 256;
                respond(
                    reader.get_mut(),
                    227,
                    &format!("Entering Passive Mode (127,0,0,1,{high},{low})"),
                )?;
            }
            "EPSV" => {
                let listener = TcpListener::bind("127.0.0.1:0")?;
                listener.set_nonblocking(true)?;
                let port = listener.local_addr()?.port();
                passive = Some(listener);
                respond(
                    reader.get_mut(),
                    229,
                    &format!("Entering Extended Passive Mode (|||{port}|)"),
                )?;
            }
            "MLST" => {
                let response = {
                    let state = state.lock().expect("state");
                    if state.disable_mlsx {
                        Err((500, "MLST not understood"))
                    } else {
                        state
                            .normalize(&argument)
                            .and_then(|path| {
                                state
                                    .get(&path)
                                    .map(|node| (path.clone(), ServerState::facts(&path, node)))
                            })
                            .ok_or((550, "No such file or directory"))
                    }
                };
                match response {
                    Ok((path, facts)) => {
                        write!(
                            reader.get_mut(),
                            "250-Listing {path}\r\n {facts}\r\n250 End\r\n"
                        )?;
                        reader.get_mut().flush()?;
                    }
                    Err((code, message)) => respond(reader.get_mut(), code, message)?,
                }
            }
            "MLSD" | "LIST" | "NLST" => {
                let is_mlsd = verb == "MLSD";
                let lines = {
                    let state = state.lock().expect("state");
                    if is_mlsd && state.disable_mlsx {
                        None
                    } else {
                        let path = state.normalize(&argument).unwrap_or_else(|| "/".to_owned());
                        if matches!(state.get(&path), Some(Node::Dir)) {
                            Some(
                                state
                                    .children(&path)
                                    .into_iter()
                                    .map(|(name, node)| {
                                        let full = if path == "/" {
                                            format!("/{name}")
                                        } else {
                                            format!("{path}/{name}")
                                        };
                                        if verb == "NLST" {
                                            name
                                        } else if is_mlsd {
                                            ServerState::facts(&full, &node)
                                        } else {
                                            ServerState::list_line(&full, &node)
                                        }
                                    })
                                    .collect::<Vec<_>>(),
                            )
                        } else {
                            None
                        }
                    }
                };
                let Some(lines) = lines else {
                    if is_mlsd && state.lock().expect("state").disable_mlsx {
                        respond(reader.get_mut(), 500, "MLSD not understood")?;
                    } else {
                        respond(reader.get_mut(), 550, "No such file or directory")?;
                    }
                    continue;
                };

                let Some(listener) = passive.take() else {
                    respond(reader.get_mut(), 425, "Use PASV first")?;
                    continue;
                };
                respond(reader.get_mut(), 150, "Opening data connection")?;
                let mut data = match accept_data(&listener, tls) {
                    Ok(data) => data,
                    Err(error) => {
                        respond(reader.get_mut(), 425, &format!("Data error: {error}"))?;
                        continue;
                    }
                };
                for line in lines {
                    writeln!(data, "{line}")?;
                }
                data.flush()?;
                drop(data);
                respond(reader.get_mut(), 226, "Transfer complete")?;
            }
            "SIZE" => {
                let state = state.lock().expect("state");
                let path = state.normalize(&argument);
                let size = path
                    .as_deref()
                    .and_then(|path| state.get(path))
                    .and_then(|node| match node {
                        Node::File(content) => Some(content.len()),
                        Node::Dir => None,
                    });
                drop(state);
                if let Some(size) = size {
                    respond(reader.get_mut(), 213, &size.to_string())?;
                } else {
                    respond(reader.get_mut(), 550, "No such file or directory")?;
                }
            }
            "RETR" => {
                let state = state.lock().expect("state");
                let path = state.normalize(&argument);
                let content = path
                    .as_deref()
                    .and_then(|path| state.get(path))
                    .and_then(|node| match node {
                        Node::File(content) => Some(content.clone()),
                        Node::Dir => None,
                    });
                drop(state);
                let Some(content) = content else {
                    respond(reader.get_mut(), 550, "No such file or directory")?;
                    continue;
                };
                let Some(listener) = passive.take() else {
                    respond(reader.get_mut(), 425, "Use PASV first")?;
                    continue;
                };
                respond(reader.get_mut(), 150, "Opening data connection")?;
                let mut data = match accept_data(&listener, tls) {
                    Ok(data) => data,
                    Err(error) => {
                        respond(reader.get_mut(), 425, &format!("Data error: {error}"))?;
                        continue;
                    }
                };
                data.write_all(&content)?;
                data.flush()?;
                drop(data);
                respond(reader.get_mut(), 226, "Transfer complete")?;
            }
            "STOR" => {
                let guard = state.lock().expect("state");
                let path = guard.normalize(&argument);
                let parent_exists = path
                    .as_deref()
                    .and_then(ServerState::parent)
                    .is_some_and(|parent| matches!(guard.get(&parent), Some(Node::Dir)));
                let is_dir = path
                    .as_deref()
                    .is_some_and(|path| matches!(guard.get(path), Some(Node::Dir)));
                let fail = guard.fail_stor;
                drop(guard);
                if !parent_exists || is_dir || path.is_none() {
                    respond(reader.get_mut(), 550, "No such file or directory")?;
                    continue;
                }
                let path = path.expect("checked");
                let Some(listener) = passive.take() else {
                    respond(reader.get_mut(), 425, "Use PASV first")?;
                    continue;
                };
                respond(reader.get_mut(), 150, "Opening data connection")?;
                let mut data = match accept_data(&listener, tls) {
                    Ok(data) => data,
                    Err(error) => {
                        respond(reader.get_mut(), 425, &format!("Data error: {error}"))?;
                        continue;
                    }
                };
                let mut content = Vec::new();
                data.read_to_end(&mut content)?;
                drop(data);
                if fail {
                    // Keep the partial data visible, like a server that failed
                    // after receiving bytes; the backend must remove it.
                    state
                        .lock()
                        .expect("state")
                        .entries
                        .insert(path, Node::File(content));
                    respond(reader.get_mut(), 552, "Transfer aborted")?;
                    continue;
                }
                state
                    .lock()
                    .expect("state")
                    .entries
                    .insert(path, Node::File(content));
                respond(reader.get_mut(), 226, "Transfer complete")?;
            }
            "MKD" | "XMKD" => {
                let mut state = state.lock().expect("state");
                let Some(path) = state.normalize(&argument) else {
                    drop(state);
                    respond(reader.get_mut(), 550, "Invalid path")?;
                    continue;
                };
                let parent_ok = ServerState::parent(&path)
                    .is_some_and(|parent| matches!(state.get(&parent), Some(Node::Dir)));
                if state.get(&path).is_some() {
                    drop(state);
                    respond(reader.get_mut(), 550, "File exists")?;
                } else if !parent_ok {
                    drop(state);
                    respond(reader.get_mut(), 550, "No such file or directory")?;
                } else {
                    state.entries.insert(path.clone(), Node::Dir);
                    drop(state);
                    respond(reader.get_mut(), 257, &format!("\"{path}\" created"))?;
                }
            }
            "RMD" | "XRMD" => {
                let mut state = state.lock().expect("state");
                let Some(path) = state.normalize(&argument) else {
                    drop(state);
                    respond(reader.get_mut(), 550, "Invalid path")?;
                    continue;
                };
                if path == "/" {
                    drop(state);
                    respond(reader.get_mut(), 550, "Cannot remove root")?;
                    continue;
                }
                let is_dir = matches!(state.get(&path), Some(Node::Dir));
                let empty = state.entries.keys().all(|candidate| {
                    candidate == &path || !candidate.starts_with(&format!("{path}/"))
                });
                if is_dir && empty {
                    state.entries.remove(&path);
                    drop(state);
                    respond(reader.get_mut(), 250, "Directory removed")?;
                } else {
                    drop(state);
                    respond(reader.get_mut(), 550, "Directory not empty or missing")?;
                }
            }
            "DELE" => {
                let mut state = state.lock().expect("state");
                let Some(path) = state.normalize(&argument) else {
                    drop(state);
                    respond(reader.get_mut(), 550, "Invalid path")?;
                    continue;
                };
                if matches!(state.get(&path), Some(Node::File(_))) {
                    state.entries.remove(&path);
                    drop(state);
                    respond(reader.get_mut(), 250, "File deleted")?;
                } else {
                    drop(state);
                    respond(reader.get_mut(), 550, "No such file or directory")?;
                }
            }
            "RNFR" => {
                let state = state.lock().expect("state");
                let path = state.normalize(&argument);
                if path
                    .as_deref()
                    .is_some_and(|path| state.get(path).is_some())
                {
                    rename_from = path;
                    drop(state);
                    respond(reader.get_mut(), 350, "Requested file action pending")?;
                } else {
                    drop(state);
                    respond(reader.get_mut(), 550, "No such file or directory")?;
                }
            }
            "RNTO" => {
                let mut state = state.lock().expect("state");
                let from = rename_from.take();
                let to = state.normalize(&argument);
                match (from, to) {
                    (Some(from), Some(to)) => {
                        let parent_ok = ServerState::parent(&to)
                            .is_some_and(|parent| matches!(state.get(&parent), Some(Node::Dir)));
                        if !parent_ok {
                            drop(state);
                            respond(reader.get_mut(), 550, "No such file or directory")?;
                        } else {
                            state.rename(&from, &to);
                            drop(state);
                            respond(reader.get_mut(), 250, "Renamed")?;
                        }
                    }
                    _ => {
                        drop(state);
                        respond(reader.get_mut(), 503, "Bad sequence of commands")?;
                    }
                }
            }
            _ => respond(reader.get_mut(), 502, "Command not implemented")?,
        }
    }
}

fn accept_data(
    listener: &TcpListener,
    tls: Option<&Arc<ServerConfig>>,
) -> io::Result<Box<dyn ReadWrite>> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "timed out waiting for data connection",
                    ));
                }
                thread::sleep(Duration::from_millis(2));
            }
            Err(error) => return Err(error),
        }
    };
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    if let Some(config) = tls {
        let connection = ServerConnection::new(Arc::clone(config))
            .map_err(|error| io::Error::other(error.to_string()))?;
        Ok(Box::new(ServerTlsStream {
            stream: StreamOwned::new(connection, stream),
        }))
    } else {
        Ok(Box::new(stream))
    }
}

/// TLS server data stream that sends `close_notify` on drop, as a compliant
/// TLS peer should before closing a data connection.
struct ServerTlsStream {
    stream: StreamOwned<ServerConnection, TcpStream>,
}

impl Read for ServerTlsStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.stream.read(buf)
    }
}

impl Write for ServerTlsStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.stream.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

impl Drop for ServerTlsStream {
    fn drop(&mut self) {
        let _ = self.stream.flush();
        self.stream.conn.send_close_notify();
        let _ = self.stream.conn.write_tls(&mut self.stream.sock);
        let _ = self.stream.sock.flush();
    }
}
