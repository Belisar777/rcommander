//! Offline tests for the FTP/FTPS backend.
//!
//! These tests start an in-process FTP server on loopback; no external
//! network or installed FTP server is required.

use super::*;

use crate::transfer::{
    TransferOptions, TransferPhase, transfer_entry, transfer_entry_with_progress,
};

#[path = "test_server.rs"]
mod test_server;

use test_server::TestFtpServer;

#[test]
fn credentials_and_config_debug_redact_secrets() {
    let credentials = FtpCredentials::new("alice", "super-secret-password");
    let debug = format!("{credentials:?}");
    assert!(debug.contains("<redacted>"), "debug: {debug}");
    assert!(!debug.contains("alice"), "debug leaked username: {debug}");
    assert!(
        !debug.contains("super-secret-password"),
        "debug leaked password: {debug}"
    );

    let config = FtpConfig::new("ftp.example.test", credentials);
    let debug = format!("{config:?}");
    assert!(
        !debug.contains("alice"),
        "config debug leaked username: {debug}"
    );
    assert!(
        !debug.contains("super-secret-password"),
        "config debug leaked password: {debug}"
    );
}

#[test]
fn invalid_config_and_credentials_are_refused() {
    for (host, message) in [("", "host"), ("bad host", "host"), ("bad\nhost", "host")] {
        let config = FtpConfig::new(host, FtpCredentials::new("alice", "secret"));
        let error = FtpBackend::connect(config).expect_err("invalid host must fail");
        assert!(
            matches!(error, CoreError::Config { .. }),
            "{message}: unexpected error {error:?}"
        );
    }

    for (username, password) in [
        ("", "secret"),
        ("alice", "bad\npassword"),
        ("bad\ruser", "secret"),
    ] {
        let config = FtpConfig::new("127.0.0.1", FtpCredentials::new(username, password));
        let error = FtpBackend::connect(config).expect_err("invalid credentials must fail");
        assert!(matches!(error, CoreError::Config { .. }));
        assert!(
            !error.to_string().contains("secret"),
            "error leaked password: {error}"
        );
    }

    let config = FtpConfig::new("127.0.0.1", FtpCredentials::new("alice", "secret")).with_port(0);
    assert!(matches!(
        FtpBackend::connect(config).expect_err("port zero must fail"),
        CoreError::Config { .. }
    ));

    let config = FtpConfig::new("127.0.0.1", FtpCredentials::new("alice", "secret"))
        .with_timeout(Duration::ZERO);
    assert!(matches!(
        FtpBackend::connect(config).expect_err("zero timeout must fail"),
        CoreError::Config { .. }
    ));
}

#[test]
fn connection_refused_is_a_typed_connection_error_without_credentials() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listener");
    let port = listener.local_addr().expect("address").port();
    drop(listener);

    let config = FtpConfig::new(
        "127.0.0.1",
        FtpCredentials::new("alice", "super-secret-password"),
    )
    .with_port(port)
    .with_timeout(Duration::from_millis(500));
    let error = FtpBackend::connect(config).expect_err("closed port must fail");

    let message = error.to_string();
    assert!(!message.contains("super-secret-password"));
    assert!(!message.contains("alice"));
    match error {
        CoreError::Connection { server, .. } => {
            assert_eq!(server, format!("127.0.0.1:{port}"));
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

#[test]
fn tls_config_rejects_missing_and_empty_ca_files() {
    let temp = tempfile::tempdir().expect("temp dir");
    let missing = temp.path().join("missing.pem");
    let error = build_tls_config(Some(&missing), "ftp.example.test:21")
        .expect_err("missing CA file must fail");
    assert!(matches!(error, CoreError::Io { .. }));

    let empty = temp.path().join("empty.pem");
    std::fs::write(&empty, b"not a certificate").expect("write");
    let error =
        build_tls_config(Some(&empty), "ftp.example.test:21").expect_err("empty CA file must fail");
    assert!(matches!(error, CoreError::Config { .. }));
}

fn connect_plain(server: &TestFtpServer) -> FtpBackend {
    FtpBackend::connect(
        FtpConfig::new(
            "127.0.0.1",
            FtpCredentials::new("alice", "super-secret-password"),
        )
        .with_port(server.port())
        .with_timeout(Duration::from_secs(5)),
    )
    .expect("connect plain FTP")
}

fn sorted_names(entries: &[FileEntry]) -> Vec<String> {
    let mut names = entries
        .iter()
        .map(FileEntry::display_name)
        .collect::<Vec<_>>();
    names.sort();
    names
}

#[test]
fn mlsx_parser_handles_four_digit_modes_symlinks_and_unsafe_names() {
    let (name, metadata) = parse_mlsx_line(
        "type=file;size=12;modify=20240102030405;unix.mode=0644;unix.uid=1000;unix.gid=1001; name with space.txt",
    )
    .expect("parse file");
    assert_eq!(name, "name with space.txt");
    assert_eq!(metadata.kind, FileKind::Regular);
    assert_eq!(metadata.size, 12);
    assert_eq!(metadata.permissions, 0o644);
    assert_eq!(metadata.uid, 1000);
    assert_eq!(metadata.gid, 1001);
    let modified = metadata.modified.expect("modified time");
    let seconds = modified
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("after epoch")
        .as_secs();
    assert_eq!(seconds, 1_704_164_645);

    let (_, metadata) =
        parse_mlsx_line("type=OS.unix=slink;size=7;modify=20240102030405.500; /pub/link")
            .expect("parse symlink");
    assert_eq!(metadata.kind, FileKind::Symlink);
    assert!(!metadata.target_is_directory);
    assert_eq!(metadata.permissions, 0);

    let (_, metadata) =
        parse_mlsx_line("type=file;size=1;modify=not-a-time; /pub/file").expect("parse no mode");
    assert_eq!(metadata.permissions, 0);
    assert!(metadata.modified.is_none());

    let entries = parse_mlsd_lines(&[
        "type=file;size=1; /../escape".to_owned(),
        "type=file;size=1; a/b".to_owned(),
        "type=file;size=1; .".to_owned(),
        "type=file;size=1; ..".to_owned(),
        "type=file;size=1; ok.txt".to_owned(),
    ]);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].0, "ok.txt");
}

#[test]
fn plain_ftp_lists_stats_and_declares_honest_capabilities() {
    let server = TestFtpServer::start_plain("alice", "super-secret-password");
    server.add_dir("/pub");
    server.add_file("/pub/readme.txt", b"hello");
    server.add_file("/top.bin", &[0, 1, 255]);
    let backend = connect_plain(&server);

    assert_eq!(
        backend.capabilities(),
        Capabilities {
            atomic_rename: false,
            chmod: false,
            chown: false,
            symlink: false,
            hardlink: false,
            resume: false,
            streaming: true,
        }
    );

    let root = backend.list(Path::new("/")).expect("list root");
    assert_eq!(sorted_names(&root), vec!["pub", "top.bin"]);
    let pub_entry = root
        .iter()
        .find(|entry| entry.display_name() == "pub")
        .expect("pub entry");
    assert_eq!(pub_entry.path, Path::new("/pub"));
    let pub_metadata = pub_entry.metadata.as_ref().expect("pub metadata");
    assert_eq!(pub_metadata.kind, FileKind::Directory);
    assert_eq!(pub_metadata.permissions, 0o755);
    assert!(pub_metadata.modified.is_some());

    let entries = backend.list(Path::new("/pub")).expect("list pub");
    assert_eq!(sorted_names(&entries), vec!["readme.txt"]);
    let metadata = entries[0].metadata.as_ref().expect("file metadata");
    assert_eq!(metadata.kind, FileKind::Regular);
    assert_eq!(metadata.size, 5);
    assert_eq!(metadata.permissions, 0o644);
    assert!(metadata.modified.is_some());
    assert_eq!(metadata.uid, 1000);
    assert_eq!(metadata.gid, 1000);

    let stat = backend
        .stat(Path::new("/pub/readme.txt"))
        .expect("stat file");
    assert_eq!(stat.name, "readme.txt");
    assert_eq!(stat.path, Path::new("/pub/readme.txt"));
    assert_eq!(stat.kind(), Some(FileKind::Regular));
    assert_eq!(stat.metadata.as_ref().expect("metadata").size, 5);

    let stat_dir = backend.stat(Path::new("/pub")).expect("stat dir");
    assert_eq!(stat_dir.kind(), Some(FileKind::Directory));
    assert!(stat_dir.is_directory());

    let stat_root = backend.stat(Path::new("/")).expect("stat root");
    assert_eq!(stat_root.kind(), Some(FileKind::Directory));

    match backend
        .stat(Path::new("/missing"))
        .expect_err("missing stat")
    {
        CoreError::Io { path, source } => {
            assert_eq!(path, Path::new("/missing"));
            assert_eq!(source.kind(), io::ErrorKind::NotFound);
        }
        other => panic!("unexpected error: {other:?}"),
    }

    assert!(backend.list(Path::new("/missing")).is_err());
    assert!(backend.list(Path::new("/pub/readme.txt")).is_err());
}

#[test]
fn plain_ftp_falls_back_to_list_when_mlsx_is_unsupported() {
    let server = TestFtpServer::start_plain("alice", "super-secret-password");
    server.add_dir("/pub");
    server.add_file("/pub/a.txt", b"abcde");
    server.set_disable_mlsx(true);
    let backend = connect_plain(&server);

    let entries = backend.list(Path::new("/pub")).expect("list fallback");
    assert_eq!(sorted_names(&entries), vec!["a.txt"]);
    let metadata = entries[0].metadata.as_ref().expect("metadata");
    assert_eq!(metadata.kind, FileKind::Regular);
    assert_eq!(metadata.size, 5);
    assert_eq!(metadata.permissions, 0o644);
    assert!(metadata.modified.is_some());

    let stat = backend
        .stat(Path::new("/pub/a.txt"))
        .expect("stat fallback");
    assert_eq!(stat.kind(), Some(FileKind::Regular));
    assert!(matches!(
        backend.stat(Path::new("/pub/missing")),
        Err(CoreError::Io { .. })
    ));
    assert!(backend.list(Path::new("/missing")).is_err());
}

#[test]
fn plain_ftp_reads_and_writes_through_temporary_siblings() {
    let server = TestFtpServer::start_plain("alice", "super-secret-password");
    server.add_dir("/pub");
    server.add_file("/pub/readme.txt", b"hello");
    let backend = connect_plain(&server);

    assert_eq!(
        backend
            .read_file(Path::new("/pub/readme.txt"))
            .expect("read"),
        b"hello"
    );
    match backend
        .read_file(Path::new("/pub/missing"))
        .expect_err("missing read")
    {
        CoreError::Io { path, source } => {
            assert_eq!(path, Path::new("/pub/missing"));
            assert_eq!(source.kind(), io::ErrorKind::NotFound);
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(backend.read_file(Path::new("/pub")).is_err());

    let written = backend
        .write_file(Path::new("/pub"), OsStr::new("new.txt"), b"created", false)
        .expect("write new");
    assert_eq!(written, Path::new("/pub/new.txt"));
    assert_eq!(server.file("/pub/new.txt").expect("file"), b"created");
    assert_eq!(server.names("/pub"), vec!["new.txt", "readme.txt"]);

    match backend
        .write_file(Path::new("/pub"), OsStr::new("new.txt"), b"changed", false)
        .expect_err("existing target must fail")
    {
        CoreError::Io { path, source } => {
            assert_eq!(path, Path::new("/pub/new.txt"));
            assert_eq!(source.kind(), io::ErrorKind::AlreadyExists);
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert_eq!(server.file("/pub/new.txt").expect("file"), b"created");

    backend
        .write_file(Path::new("/pub"), OsStr::new("new.txt"), b"changed", true)
        .expect("replace");
    assert_eq!(server.file("/pub/new.txt").expect("file"), b"changed");
    assert_eq!(server.names("/pub"), vec!["new.txt", "readme.txt"]);

    match backend
        .write_file(Path::new("/missing"), OsStr::new("file.txt"), b"x", false)
        .expect_err("missing parent must fail")
    {
        CoreError::Io { source, .. } => assert_eq!(source.kind(), io::ErrorKind::NotFound),
        other => panic!("unexpected error: {other:?}"),
    }

    server.add_dir("/pub/dir");
    match backend
        .write_file(Path::new("/pub"), OsStr::new("dir"), b"data", true)
        .expect_err("directory target must be refused")
    {
        CoreError::Refused { .. } => {}
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(server.is_dir("/pub/dir"));

    let created = backend
        .create_file(Path::new("/pub"), OsStr::new("empty.txt"))
        .expect("create empty file");
    assert_eq!(created, Path::new("/pub/empty.txt"));
    assert_eq!(server.file("/pub/empty.txt").expect("file"), b"");
    match backend
        .create_file(Path::new("/pub"), OsStr::new("empty.txt"))
        .expect_err("existing empty file must fail")
    {
        CoreError::Io { source, .. } => assert_eq!(source.kind(), io::ErrorKind::AlreadyExists),
        other => panic!("unexpected error: {other:?}"),
    }

    // A server that fails after receiving the bytes must leave the original
    // target intact and the backend must remove the temporary file.
    server.add_file("/pub/target.txt", b"original");
    server.set_fail_stor(true);
    let error = backend
        .write_file(
            Path::new("/pub"),
            OsStr::new("target.txt"),
            b"replacement",
            true,
        )
        .expect_err("failed upload must fail");
    assert!(
        matches!(error, CoreError::Remote { .. }),
        "unexpected error: {error:?}"
    );
    assert_eq!(server.file("/pub/target.txt").expect("file"), b"original");
    assert!(
        server
            .names("/pub")
            .iter()
            .all(|name| !name.starts_with(".rcommander_")),
        "temporary file remained: {:?}",
        server.names("/pub")
    );
    server.set_fail_stor(false);
    backend
        .write_file(
            Path::new("/pub"),
            OsStr::new("target.txt"),
            b"replacement",
            true,
        )
        .expect("retry succeeds");
    assert_eq!(
        server.file("/pub/target.txt").expect("file"),
        b"replacement"
    );
}

#[test]
fn plain_ftp_manages_directories_renames_moves_and_copies() {
    let server = TestFtpServer::start_plain("alice", "super-secret-password");
    server.add_dir("/pub");
    server.add_dir("/pub/sub");
    server.add_file("/pub/readme.txt", b"hello");
    server.add_file("/pub/target.txt", b"keep");
    server.add_file("/pub/sub/deep.txt", b"deep");
    server.add_file("/other.txt", b"other");
    let backend = connect_plain(&server);

    let created = backend
        .create_dir(Path::new("/pub"), OsStr::new("newdir"))
        .expect("create dir");
    assert_eq!(created, Path::new("/pub/newdir"));
    assert!(server.is_dir("/pub/newdir"));
    match backend
        .create_dir(Path::new("/pub"), OsStr::new("newdir"))
        .expect_err("existing dir must fail")
    {
        CoreError::Io { source, .. } => assert_eq!(source.kind(), io::ErrorKind::AlreadyExists),
        other => panic!("unexpected error: {other:?}"),
    }
    match backend
        .create_dir(Path::new("/missing"), OsStr::new("dir"))
        .expect_err("missing parent must fail")
    {
        CoreError::Io { source, .. } => assert_eq!(source.kind(), io::ErrorKind::NotFound),
        other => panic!("unexpected error: {other:?}"),
    }

    let renamed = backend
        .rename(Path::new("/pub/readme.txt"), OsStr::new("notes.txt"), false)
        .expect("rename");
    assert_eq!(renamed, Path::new("/pub/notes.txt"));
    assert_eq!(server.file("/pub/notes.txt").expect("file"), b"hello");
    assert!(!server.exists("/pub/readme.txt"));

    match backend
        .rename(Path::new("/pub/notes.txt"), OsStr::new("target.txt"), false)
        .expect_err("existing rename target must fail")
    {
        CoreError::Io { source, .. } => assert_eq!(source.kind(), io::ErrorKind::AlreadyExists),
        other => panic!("unexpected error: {other:?}"),
    }
    assert_eq!(server.file("/pub/notes.txt").expect("file"), b"hello");
    assert_eq!(server.file("/pub/target.txt").expect("file"), b"keep");

    backend
        .rename(Path::new("/pub/notes.txt"), OsStr::new("target.txt"), true)
        .expect("rename replace");
    assert_eq!(server.file("/pub/target.txt").expect("file"), b"hello");
    assert!(!server.exists("/pub/notes.txt"));
    assert!(
        server
            .names("/pub")
            .iter()
            .all(|name| !name.starts_with(".rcommander_"))
    );

    match backend
        .rename(Path::new("/pub/missing"), OsStr::new("x"), false)
        .expect_err("missing rename source")
    {
        CoreError::Io { source, .. } => assert_eq!(source.kind(), io::ErrorKind::NotFound),
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(matches!(
        backend.rename(Path::new("/pub/target.txt"), OsStr::new(".."), false),
        Err(CoreError::Refused { .. })
    ));

    let moved = backend
        .move_entry(
            Path::new("/other.txt"),
            Path::new("/pub"),
            OsStr::new("moved.txt"),
            false,
        )
        .expect("move");
    assert_eq!(moved, Path::new("/pub/moved.txt"));
    assert_eq!(server.file("/pub/moved.txt").expect("file"), b"other");
    assert!(!server.exists("/other.txt"));

    match backend
        .move_entry(
            Path::new("/pub/moved.txt"),
            Path::new("/pub"),
            OsStr::new("target.txt"),
            false,
        )
        .expect_err("move onto existing target")
    {
        CoreError::Io { source, .. } => assert_eq!(source.kind(), io::ErrorKind::AlreadyExists),
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(server.exists("/pub/moved.txt"));
    assert_eq!(server.file("/pub/target.txt").expect("file"), b"hello");

    backend
        .move_entry(
            Path::new("/pub/moved.txt"),
            Path::new("/pub"),
            OsStr::new("target.txt"),
            true,
        )
        .expect("move replace");
    assert_eq!(server.file("/pub/target.txt").expect("file"), b"other");
    assert!(!server.exists("/pub/moved.txt"));

    assert!(matches!(
        backend.move_entry(
            Path::new("/pub"),
            Path::new("/pub"),
            OsStr::new("inner"),
            false
        ),
        Err(CoreError::Refused { .. })
    ));
    assert!(matches!(
        backend.move_entry(
            Path::new("/pub"),
            Path::new("/pub/sub"),
            OsStr::new("inner"),
            false
        ),
        Err(CoreError::Refused { .. })
    ));
    match backend
        .move_entry(
            Path::new("/missing"),
            Path::new("/"),
            OsStr::new("x"),
            false,
        )
        .expect_err("missing move source")
    {
        CoreError::Io { source, .. } => assert_eq!(source.kind(), io::ErrorKind::NotFound),
        other => panic!("unexpected error: {other:?}"),
    }

    let copied = backend
        .copy(
            Path::new("/pub/target.txt"),
            Path::new("/"),
            OsStr::new("copy.txt"),
            false,
        )
        .expect("copy file");
    assert_eq!(copied, Path::new("/copy.txt"));
    assert_eq!(server.file("/copy.txt").expect("file"), b"other");
    match backend
        .copy(
            Path::new("/pub/target.txt"),
            Path::new("/"),
            OsStr::new("copy.txt"),
            false,
        )
        .expect_err("copy onto existing target")
    {
        CoreError::Io { source, .. } => assert_eq!(source.kind(), io::ErrorKind::AlreadyExists),
        other => panic!("unexpected error: {other:?}"),
    }
    backend
        .copy(
            Path::new("/pub/target.txt"),
            Path::new("/"),
            OsStr::new("copy.txt"),
            true,
        )
        .expect("copy replace");

    let copied_dir = backend
        .copy(
            Path::new("/pub/sub"),
            Path::new("/"),
            OsStr::new("sub_copy"),
            false,
        )
        .expect("copy directory");
    assert_eq!(copied_dir, Path::new("/sub_copy"));
    assert_eq!(server.file("/sub_copy/deep.txt").expect("file"), b"deep");
    assert!(matches!(
        backend.copy(
            Path::new("/pub/sub"),
            Path::new("/pub/sub"),
            OsStr::new("inner"),
            false
        ),
        Err(CoreError::Refused { .. })
    ));
    assert!(matches!(
        backend.copy(
            Path::new("/"),
            Path::new("/"),
            OsStr::new("root_copy"),
            false
        ),
        Err(CoreError::Refused { .. })
    ));
    match backend
        .copy(
            Path::new("/missing"),
            Path::new("/"),
            OsStr::new("x"),
            false,
        )
        .expect_err("missing copy source")
    {
        CoreError::Io { source, .. } => assert_eq!(source.kind(), io::ErrorKind::NotFound),
        other => panic!("unexpected error: {other:?}"),
    }

    backend
        .remove_entry(Path::new("/copy.txt"), false)
        .expect("remove file");
    assert!(!server.exists("/copy.txt"));
    match backend
        .remove_entry(Path::new("/copy.txt"), false)
        .expect_err("missing remove")
    {
        CoreError::Io { source, .. } => assert_eq!(source.kind(), io::ErrorKind::NotFound),
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(matches!(
        backend.remove_entry(Path::new("/sub_copy"), false),
        Err(CoreError::Refused { .. })
    ));
    assert!(server.is_dir("/sub_copy"));
    backend
        .remove_entry(Path::new("/sub_copy"), true)
        .expect("recursive remove");
    assert!(!server.exists("/sub_copy"));
    assert!(matches!(
        backend.remove_entry(Path::new("/"), true),
        Err(CoreError::Refused { .. })
    ));

    for error in [
        backend
            .create_symlink(
                Path::new("/target"),
                Path::new("/"),
                OsStr::new("link"),
                false,
            )
            .expect_err("symlink unsupported"),
        backend
            .create_hardlink(
                Path::new("/pub/target.txt"),
                Path::new("/"),
                OsStr::new("hard"),
            )
            .expect_err("hardlink unsupported"),
        backend
            .chmod(Path::new("/pub/target.txt"), 0o600)
            .expect_err("chmod unsupported"),
        backend
            .chown(Path::new("/pub/target.txt"), 1000, 1000)
            .expect_err("chown unsupported"),
    ] {
        match error {
            CoreError::Unsupported { operation } => assert!(!operation.is_empty()),
            other => panic!("unexpected error: {other:?}"),
        }
    }
}

#[test]
fn plain_ftp_refuses_invalid_remote_paths_before_sending_commands() {
    let server = TestFtpServer::start_plain("alice", "super-secret-password");
    server.add_dir("/pub");
    let backend = connect_plain(&server);
    let commands_before = server.commands().len();

    let invalid_paths = [
        Path::new("relative"),
        Path::new("/pub/../etc"),
        Path::new("/pub/./x"),
        Path::new("/bad\npath"),
        Path::new("/bad\rpath"),
        Path::new("/bad\0path"),
    ];
    for path in invalid_paths {
        assert!(matches!(backend.list(path), Err(CoreError::Refused { .. })));
        assert!(matches!(backend.stat(path), Err(CoreError::Refused { .. })));
        assert!(matches!(
            backend.read_file(path),
            Err(CoreError::Refused { .. })
        ));
        assert!(matches!(
            backend.remove_entry(path, true),
            Err(CoreError::Refused { .. })
        ));
    }

    for name in ["", ".", "..", "a/b", "bad\nname", "bad\rname", "bad\0name"] {
        assert!(matches!(
            backend.write_file(Path::new("/pub"), OsStr::new(name), b"x", true),
            Err(CoreError::Refused { .. })
        ));
        assert!(matches!(
            backend.create_dir(Path::new("/pub"), OsStr::new(name)),
            Err(CoreError::Refused { .. })
        ));
        assert!(matches!(
            backend.create_file(Path::new("/pub"), OsStr::new(name)),
            Err(CoreError::Refused { .. })
        ));
        assert!(matches!(
            backend.rename(Path::new("/pub/x"), OsStr::new(name), true),
            Err(CoreError::Refused { .. })
        ));
    }

    use std::os::unix::ffi::OsStringExt;
    let non_utf8 = std::ffi::OsString::from_vec(b"bad\xff".to_vec());
    assert!(matches!(
        backend.write_file(Path::new("/pub"), &non_utf8, b"x", true),
        Err(CoreError::Refused { .. })
    ));
    let non_utf8_path = PathBuf::from(std::ffi::OsString::from_vec(b"/bad\xff".to_vec()));
    assert!(matches!(
        backend.list(&non_utf8_path),
        Err(CoreError::Refused { .. })
    ));

    assert_eq!(server.commands().len(), commands_before);
    assert!(
        server
            .commands()
            .iter()
            .all(|command| !command.contains("bad")),
        "invalid path leaked into a command: {:?}",
        server.commands()
    );
}

#[test]
fn authentication_failure_is_typed_and_redacts_credentials() {
    let server = TestFtpServer::start_plain("alice", "super-secret-password");
    let expected_port = server.port();
    let config = FtpConfig::new(
        "127.0.0.1",
        FtpCredentials::new("alice", "wrong-secret-password"),
    )
    .with_port(expected_port)
    .with_timeout(Duration::from_secs(5));
    let error = FtpBackend::connect(config).expect_err("wrong password must fail");
    let message = error.to_string();
    assert!(!message.contains("alice"), "username leaked: {message}");
    assert!(
        !message.contains("wrong-secret-password"),
        "password leaked: {message}"
    );
    match error {
        CoreError::Authentication { server, .. } => {
            assert_eq!(server, format!("127.0.0.1:{}", expected_port));
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(
        server
            .commands()
            .iter()
            .any(|command| command == "PASS <redacted>"),
        "test server should redact PASS: {:?}",
        server.commands()
    );
}

fn tls_material(temp: &tempfile::TempDir) -> (PathBuf, Vec<u8>, Vec<u8>) {
    let rcgen::CertifiedKey { cert, signing_key } =
        rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).expect("generate cert");
    let ca_path = temp.path().join("ca.pem");
    std::fs::write(&ca_path, cert.pem()).expect("write CA");
    let cert_der = cert.der().to_vec();
    let key_der = signing_key.serialize_der();
    (ca_path, cert_der, key_der)
}

#[test]
fn ftps_verifies_the_certificate_before_sending_credentials() {
    let temp = tempfile::tempdir().expect("temp dir");
    let (ca_path, cert_der, key_der) = tls_material(&temp);
    let server = TestFtpServer::start_secure("alice", "super-secret-password", cert_der, key_der);

    // Without a trust anchor for the self-signed test certificate the
    // connection must fail verification instead of being accepted.
    let untrusted = FtpConfig::new(
        "127.0.0.1",
        FtpCredentials::new("alice", "super-secret-password"),
    )
    .with_port(server.port())
    .with_security(FtpSecurity::ExplicitTls)
    .with_tls_server_name("localhost")
    .with_timeout(Duration::from_secs(5));
    let error = FtpBackend::connect(untrusted).expect_err("unknown certificate must fail");
    let message = error.to_string();
    assert!(matches!(error, CoreError::Verification { .. }), "{error:?}");
    assert!(!message.contains("alice"));
    assert!(!message.contains("super-secret-password"));
    assert!(
        server
            .commands()
            .iter()
            .all(|command| !command.starts_with("USER") && !command.starts_with("PASS")),
        "credentials must not be sent before TLS verification: {:?}",
        server.commands()
    );

    // The certificate is only valid for localhost, not for a wrong name.
    let wrong_name = FtpConfig::new(
        "127.0.0.1",
        FtpCredentials::new("alice", "super-secret-password"),
    )
    .with_port(server.port())
    .with_security(FtpSecurity::ExplicitTls)
    .with_ca_cert_file(&ca_path)
    .with_tls_server_name("wrong.example.test")
    .with_timeout(Duration::from_secs(5));
    let error = FtpBackend::connect(wrong_name).expect_err("wrong certificate name must fail");
    assert!(matches!(error, CoreError::Verification { .. }), "{error:?}");

    // With the explicit test CA and matching name the TLS connection works.
    let config = FtpConfig::new(
        "127.0.0.1",
        FtpCredentials::new("alice", "super-secret-password"),
    )
    .with_port(server.port())
    .with_security(FtpSecurity::ExplicitTls)
    .with_ca_cert_file(&ca_path)
    .with_tls_server_name("localhost")
    .with_timeout(Duration::from_secs(5));
    let backend = FtpBackend::connect(config).expect("connect FTPS");
    server.add_dir("/pub");
    server.add_file("/pub/data.txt", b"secure");

    assert_eq!(
        backend
            .read_file(Path::new("/pub/data.txt"))
            .expect("secure read"),
        b"secure"
    );
    backend
        .write_file(Path::new("/pub"), OsStr::new("new.txt"), b"uploaded", false)
        .expect("secure write");
    assert_eq!(server.file("/pub/new.txt").expect("file"), b"uploaded");

    let commands = server.commands();
    assert_eq!(
        commands.first().map(String::as_str),
        Some("AUTH TLS"),
        "TLS must be negotiated before login: {commands:?}"
    );
    assert!(
        commands.iter().any(|command| command == "PASS <redacted>"),
        "login should occur over TLS: {commands:?}"
    );
    assert!(
        commands
            .iter()
            .all(|command| !command.contains("super-secret-password")),
        "credentials leaked into commands: {commands:?}"
    );

    // Wrong credentials over TLS still produce a typed authentication error.
    let wrong_password = FtpConfig::new(
        "127.0.0.1",
        FtpCredentials::new("alice", "wrong-secret-password"),
    )
    .with_port(server.port())
    .with_security(FtpSecurity::ExplicitTls)
    .with_ca_cert_file(&ca_path)
    .with_tls_server_name("localhost")
    .with_timeout(Duration::from_secs(5));
    let error = FtpBackend::connect(wrong_password).expect_err("wrong password must fail");
    assert!(
        matches!(error, CoreError::Authentication { .. }),
        "{error:?}"
    );
    assert!(!error.to_string().contains("wrong-secret-password"));
}

#[test]
fn closed_server_reports_a_typed_connection_error() {
    let server = TestFtpServer::start_plain("alice", "super-secret-password");
    let backend = connect_plain(&server);
    drop(server);

    let error = backend
        .list(Path::new("/"))
        .expect_err("closed server must fail");
    assert!(
        matches!(error, CoreError::Connection { .. }),
        "unexpected error: {error:?}"
    );
}

/// Verifies scenario 6 from SPEC.md offline against in-process loopback
/// FTP/FTPS servers: transfers work in both directions and an interrupted
/// transfer leaves the previous target byte-for-byte intact.
fn scenario_6_transfers_both_ways_and_preserves_the_target_on_interruption(
    source_server: &TestFtpServer,
    source: &FtpBackend,
    destination_server: &TestFtpServer,
    destination: &FtpBackend,
) {
    source_server.add_dir("/up");
    source_server.add_file("/up/upload.txt", b"upload payload");
    destination_server.add_dir("/down");

    // Server -> server (upload direction).
    let report = transfer_entry(
        source,
        Path::new("/up/upload.txt"),
        destination,
        Path::new("/down"),
        OsStr::new("upload.txt"),
        TransferOptions::copy(),
    )
    .expect("copy from source server to destination server");
    assert_eq!(report.files, 1);
    assert_eq!(report.bytes, 14);
    assert_eq!(
        destination_server
            .file("/down/upload.txt")
            .expect("uploaded file"),
        b"upload payload"
    );
    assert_eq!(
        source_server.file("/up/upload.txt").expect("source kept"),
        b"upload payload"
    );

    // Destination -> source (download direction).
    source_server.add_dir("/back");
    let report = transfer_entry(
        destination,
        Path::new("/down/upload.txt"),
        source,
        Path::new("/back"),
        OsStr::new("download.txt"),
        TransferOptions::copy(),
    )
    .expect("copy back in the other direction");
    assert_eq!(report.bytes, 14);
    assert_eq!(
        source_server
            .file("/back/download.txt")
            .expect("downloaded file"),
        b"upload payload"
    );

    // Cooperative cancellation right before installing the verified copy must
    // leave the previous target untouched and remove all temporary siblings.
    source_server.add_file("/up/replacement.bin", b"new replacement bytes");
    destination_server.add_file("/down/keep.bin", b"old target bytes");
    let error = transfer_entry_with_progress(
        source,
        Path::new("/up/replacement.bin"),
        destination,
        Path::new("/down"),
        OsStr::new("keep.bin"),
        TransferOptions::copy().with_replace(true),
        &mut |progress| {
            if progress.phase == TransferPhase::Installing {
                return Err(CoreError::Refused {
                    reason: "interrupted by acceptance test".to_owned(),
                });
            }
            Ok(())
        },
    )
    .expect_err("cancel before install must abort");
    assert!(error.to_string().contains("interrupted"), "{error}");
    assert_eq!(
        destination_server
            .file("/down/keep.bin")
            .expect("old target"),
        b"old target bytes"
    );
    assert_eq!(
        destination_server.names("/down"),
        vec!["keep.bin".to_owned(), "upload.txt".to_owned()]
    );

    // A server failure in the middle of the data transfer must also preserve
    // the previous target and clean up temporary staging.
    destination_server.set_fail_stor(true);
    let error = transfer_entry(
        source,
        Path::new("/up/replacement.bin"),
        destination,
        Path::new("/down"),
        OsStr::new("keep.bin"),
        TransferOptions::copy().with_replace(true),
    )
    .expect_err("failed upload must abort");
    assert!(
        matches!(error, CoreError::Io { .. } | CoreError::Remote { .. }),
        "unexpected error: {error:?}"
    );
    assert_eq!(
        destination_server
            .file("/down/keep.bin")
            .expect("old target"),
        b"old target bytes"
    );
    assert_eq!(
        destination_server.names("/down"),
        vec!["keep.bin".to_owned(), "upload.txt".to_owned()]
    );
    destination_server.set_fail_stor(false);
}

#[test]
fn scenario_6_plain_ftp_transfers_both_ways_and_preserves_target_on_interruption() {
    let server_a = TestFtpServer::start_plain("alice", "super-secret-password");
    let server_b = TestFtpServer::start_plain("bob", "another-secret-password");
    let backend_a = connect_plain(&server_a);
    let backend_b = FtpBackend::connect(
        FtpConfig::new(
            "127.0.0.1",
            FtpCredentials::new("bob", "another-secret-password"),
        )
        .with_port(server_b.port())
        .with_timeout(Duration::from_secs(5)),
    )
    .expect("connect destination FTP");
    scenario_6_transfers_both_ways_and_preserves_the_target_on_interruption(
        &server_a, &backend_a, &server_b, &backend_b,
    );
}

#[test]
fn scenario_6_ftps_transfers_both_ways_and_preserves_target_on_interruption() {
    let temp = tempfile::tempdir().expect("temp dir");
    let (ca_path, cert_der, key_der) = tls_material(&temp);
    let server_a = TestFtpServer::start_secure(
        "alice",
        "super-secret-password",
        cert_der.clone(),
        key_der.clone(),
    );
    let server_b = TestFtpServer::start_secure("bob", "another-secret-password", cert_der, key_der);
    let connect_ftps = |user: &str, password: &str, port: u16| {
        FtpBackend::connect(
            FtpConfig::new("127.0.0.1", FtpCredentials::new(user, password))
                .with_port(port)
                .with_security(FtpSecurity::ExplicitTls)
                .with_ca_cert_file(&ca_path)
                .with_tls_server_name("localhost")
                .with_timeout(Duration::from_secs(5)),
        )
        .expect("connect FTPS")
    };
    let backend_a = connect_ftps("alice", "super-secret-password", server_a.port());
    let backend_b = connect_ftps("bob", "another-secret-password", server_b.port());
    scenario_6_transfers_both_ways_and_preserves_the_target_on_interruption(
        &server_a, &backend_a, &server_b, &backend_b,
    );
}
