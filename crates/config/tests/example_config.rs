//! Verifies that the committed `config.example.toml` matches the schema.
//!
//! The example is part of the user-facing documentation, so it must keep
//! parsing and validating after every schema change.

use std::fs;
use std::path::PathBuf;

use rcommander_config::{
    Associations, Column, Config, ContextMenus, CustomActions, External, Favorites, KeyProfile,
    Keybindings, Layout, Panels, SortKey,
};

fn example_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("config.example.toml")
}

#[test]
fn example_config_exists() {
    let path = example_path();

    assert!(
        path.is_file(),
        "missing example configuration: {}",
        path.display()
    );
}

#[test]
fn example_config_parses_and_validates() {
    let text = fs::read_to_string(example_path()).expect("example configuration must be readable");

    let config = Config::from_toml_str(&text).expect("example configuration must be valid");

    assert!(config.general.show_hidden);
    assert!(config.general.confirm_delete);
    assert!(!config.general.read_only);
    assert_eq!(
        config.panels,
        Panels {
            layout: Layout::Dual,
            sort_by: SortKey::Name,
            columns: vec![Column::Name, Column::Size, Column::Date],
        }
    );
    assert_eq!(
        config.keybindings,
        Keybindings {
            profile: KeyProfile::Default,
            command_palette: "Ctrl+P".to_owned(),
            keyboard_help: "Ctrl+/".to_owned(),
            command_line: "Alt+Shift+L".to_owned(),
            run_command_with_selection: "Alt+Shift+F".to_owned(),
            shell: "Alt+Shift+H".to_owned(),
            bash: "Alt+Shift+B".to_owned(),
            zsh: "Alt+Shift+Z".to_owned(),
            terminal: "Alt+T".to_owned(),
            create_file: "Ctrl+N".to_owned(),
            create_directory: "Alt+N".to_owned(),
            rename: "Ctrl+R".to_owned(),
            batch_rename: "Ctrl+Shift+R".to_owned(),
            undo: "Ctrl+Z".to_owned(),
            copy: "Alt+D".to_owned(),
            copy_name: "Alt+Shift+C".to_owned(),
            copy_path: "Alt+Shift+P".to_owned(),
            copy_marked: "Alt+Shift+M".to_owned(),
            move_entry: "Alt+P".to_owned(),
            delete: "Delete".to_owned(),
            symlink: "Ctrl+L".to_owned(),
            hardlink: "Alt+L".to_owned(),
            chmod: "Alt+X".to_owned(),
            chown: "Alt+O".to_owned(),
            edit: "Ctrl+E".to_owned(),
            run: "Alt+Enter".to_owned(),
            toggle_hidden: "Alt+H".to_owned(),
            cycle_sort: "Alt+S".to_owned(),
            quick_filter: "Ctrl+F".to_owned(),
            history_back: "Alt+Left".to_owned(),
            history_forward: "Alt+Right".to_owned(),
            show_favorites: "Alt+B".to_owned(),
            file_info: "Alt+I".to_owned(),
            select_by_mask: "Alt+M".to_owned(),
            select_by_regex: "Alt+R".to_owned(),
            invert_selection: "Alt+V".to_owned(),
            config_dialog: "Alt+C".to_owned(),
            reload_config: "Alt+Shift+U".to_owned(),
            search: "Ctrl+S".to_owned(),
            quick_preview: "Alt+Q".to_owned(),
            extract_archive: "Ctrl+Shift+E".to_owned(),
            create_archive: "Ctrl+Shift+A".to_owned(),
            add_to_archive: "Alt+Shift+A".to_owned(),
            test_archive: "Alt+Shift+T".to_owned(),
            show_connections: "Alt+K".to_owned(),
            copy_to_other_panel: "Alt+Shift+D".to_owned(),
            cancel_transfer: "Alt+Shift+X".to_owned(),
            pause_transfer: "Alt+Shift+S".to_owned(),
            resume_transfer: "Alt+Shift+R".to_owned(),
            synchronize_directories: "Alt+Y".to_owned(),
        }
    );
    assert_eq!(
        config.external,
        External {
            editor: vec!["nano".to_owned(), "{path}".to_owned()],
            shell: None,
            bash: vec!["bash".to_owned()],
            zsh: vec!["zsh".to_owned()],
            terminal: vec!["x-terminal-emulator".to_owned()],
        }
    );
    assert_eq!(config.custom_actions, CustomActions::default());
    assert_eq!(config.context_menus, ContextMenus::default());
    assert_eq!(config.associations, Associations::default());
    assert_eq!(config.favorites, Favorites::default());
    assert_eq!(config.transfers.concurrency, 2);
    assert_eq!(config.search.ripgrep, None);
    assert_eq!(config.search.fd, None);
    assert!(config.search.saved_filters.is_empty());
    assert!(config.connections.profiles.is_empty());
}

#[test]
fn example_config_never_uses_function_keys() {
    let text = fs::read_to_string(example_path()).expect("example configuration must be readable");
    let config = Config::from_toml_str(&text).expect("example configuration must be valid");

    for chord in [
        &config.keybindings.command_palette,
        &config.keybindings.command_line,
        &config.keybindings.shell,
        &config.keybindings.bash,
        &config.keybindings.zsh,
        &config.keybindings.terminal,
        &config.keybindings.create_file,
        &config.keybindings.create_directory,
        &config.keybindings.rename,
        &config.keybindings.batch_rename,
        &config.keybindings.undo,
        &config.keybindings.copy,
        &config.keybindings.move_entry,
        &config.keybindings.delete,
        &config.keybindings.symlink,
        &config.keybindings.hardlink,
        &config.keybindings.toggle_hidden,
        &config.keybindings.cycle_sort,
        &config.keybindings.quick_filter,
        &config.keybindings.history_back,
        &config.keybindings.history_forward,
        &config.keybindings.show_favorites,
        &config.keybindings.file_info,
        &config.keybindings.select_by_mask,
        &config.keybindings.select_by_regex,
        &config.keybindings.invert_selection,
        &config.keybindings.config_dialog,
        &config.keybindings.search,
        &config.keybindings.quick_preview,
        &config.keybindings.extract_archive,
        &config.keybindings.create_archive,
        &config.keybindings.add_to_archive,
        &config.keybindings.test_archive,
        &config.keybindings.show_connections,
        &config.keybindings.copy_to_other_panel,
        &config.keybindings.cancel_transfer,
        &config.keybindings.pause_transfer,
        &config.keybindings.resume_transfer,
        &config.keybindings.synchronize_directories,
    ] {
        assert!(
            !chord.starts_with('F'),
            "default bindings must not depend on function keys: {chord}"
        );
    }
}
