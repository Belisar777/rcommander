//! Command palette, fuzzy matching and context menu model (features 003, 020).
//!
//! The palette lists actions from the active keymap together with their
//! current shortcuts. Filtering is a case-insensitive ordered subsequence
//! match over the human-readable action name, so typing `sp` finds
//! `switch panel` and `swp` finds it as well. The context menu reuses the same
//! command items for the entry or panel under the pointer. The models are pure
//! and tested without a terminal.

use rcommander_config::{Action, Keymap};

/// One executable command shown in the palette or context menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandItem {
    /// Action executed when the item is chosen.
    pub action: Action,
    /// Human-readable action name.
    pub label: String,
    /// Current shortcut from the keymap, if the action has one.
    pub shortcut: String,
}

impl CommandItem {
    /// Builds an item from a keymap binding.
    fn from_binding(action: Action, shortcut: String) -> Self {
        Self {
            action,
            label: action.to_string(),
            shortcut,
        }
    }

    /// Builds an item for an action from the current keymap.
    pub fn for_action(keymap: &Keymap, action: Action) -> Option<Self> {
        let chord = keymap.chord_for(action)?;
        Some(Self::from_binding(action, chord.to_string()))
    }
}

/// All actions present in the keymap, sorted by display name.
#[must_use]
pub fn all_command_items(keymap: &Keymap) -> Vec<CommandItem> {
    let mut items: Vec<CommandItem> = keymap
        .bindings()
        .iter()
        .map(|binding| CommandItem::from_binding(binding.action, binding.chord.to_string()))
        .collect();

    items.sort_by(|left, right| {
        left.label
            .to_lowercase()
            .cmp(&right.label.to_lowercase())
            .then_with(|| left.label.cmp(&right.label))
    });
    items
}

/// Context menu items for the entry under the cursor.
#[must_use]
pub fn entry_context_items(keymap: &Keymap) -> Vec<CommandItem> {
    [
        Action::Open,
        Action::ToggleSelection,
        Action::FileInfo,
        Action::QuickFilter,
        Action::CycleSort,
        Action::ToggleHidden,
        Action::ShowFavorites,
    ]
    .into_iter()
    .filter_map(|action| CommandItem::for_action(keymap, action))
    .collect()
}

/// Context menu items for a panel without an entry under the cursor.
#[must_use]
pub fn panel_context_items(keymap: &Keymap) -> Vec<CommandItem> {
    [
        Action::QuickFilter,
        Action::CycleSort,
        Action::ToggleHidden,
        Action::ShowFavorites,
    ]
    .into_iter()
    .filter_map(|action| CommandItem::for_action(keymap, action))
    .collect()
}

/// Case-insensitive ordered subsequence score.
///
/// Returns `None` when any query character does not appear in order. Higher
/// scores prefer consecutive matches and matches at word starts.
#[must_use]
pub fn fuzzy_score(query: &str, candidate: &str) -> Option<i64> {
    let query: Vec<char> = query.to_lowercase().chars().collect();
    if query.is_empty() {
        return Some(0);
    }

    let candidate: Vec<char> = candidate.to_lowercase().chars().collect();
    let mut query_index = 0;
    let mut previous_match: Option<usize> = None;
    let mut score = 0i64;

    for (index, character) in candidate.iter().enumerate() {
        if query.get(query_index) != Some(character) {
            continue;
        }

        score += 10;
        if previous_match.is_some_and(|previous| index == previous.saturating_add(1)) {
            score += 15;
        }
        let at_word_start = index == 0
            || candidate
                .get(index.saturating_sub(1))
                .is_some_and(|previous| !previous.is_alphanumeric());
        if at_word_start {
            score += 20;
        }
        previous_match = Some(index);
        query_index += 1;
        if query_index == query.len() {
            return Some(score);
        }
    }

    None
}

/// Interactive state of the command palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandPalette {
    items: Vec<CommandItem>,
    query: String,
    cursor: usize,
}

impl CommandPalette {
    /// Creates a palette over `items` with an empty query.
    #[must_use]
    pub fn new(items: Vec<CommandItem>) -> Self {
        Self {
            items,
            query: String::new(),
            cursor: 0,
        }
    }

    /// Current query text.
    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Selected index among the filtered items.
    #[must_use]
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Appends a character and resets the selection to the first match.
    pub fn push_char(&mut self, character: char) {
        self.query.push(character);
        self.cursor = 0;
    }

    /// Removes the last query character and resets the selection.
    pub fn pop_char(&mut self) {
        self.query.pop();
        self.cursor = 0;
    }

    /// Items matching the query ordered by score, preserving name order on ties.
    #[must_use]
    pub fn visible(&self) -> Vec<&CommandItem> {
        let mut scored: Vec<(i64, usize, &CommandItem)> = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| {
                fuzzy_score(&self.query, &item.label).map(|score| (score, index, item))
            })
            .collect();

        scored.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
        scored.into_iter().map(|(_, _, item)| item).collect()
    }

    /// Currently selected command, if the filtered list is not empty.
    #[must_use]
    pub fn selected(&self) -> Option<&CommandItem> {
        self.visible().get(self.cursor).copied()
    }

    /// Moves the selection up one match.
    pub fn move_up(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    /// Moves the selection down one match.
    pub fn move_down(&mut self) {
        let last = self.visible().len().saturating_sub(1);
        self.cursor = self.cursor.saturating_add(1).min(last);
    }

    /// Moves the selection to the first match.
    pub fn move_home(&mut self) {
        self.cursor = 0;
    }

    /// Moves the selection to the last match.
    pub fn move_end(&mut self) {
        self.cursor = self.visible().len().saturating_sub(1);
    }
}

/// Context menu anchored at a mouse position (feature 020).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextMenu {
    items: Vec<CommandItem>,
    cursor: usize,
    anchor_column: u16,
    anchor_row: u16,
}

impl ContextMenu {
    /// Creates a context menu at a terminal cell.
    #[must_use]
    pub fn new(items: Vec<CommandItem>, anchor_column: u16, anchor_row: u16) -> Self {
        Self {
            items,
            cursor: 0,
            anchor_column,
            anchor_row,
        }
    }

    /// Menu items in display order.
    #[must_use]
    pub fn items(&self) -> &[CommandItem] {
        &self.items
    }

    /// Selected index.
    #[must_use]
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Column where the menu was requested.
    #[must_use]
    pub fn anchor_column(&self) -> u16 {
        self.anchor_column
    }

    /// Row where the menu was requested.
    #[must_use]
    pub fn anchor_row(&self) -> u16 {
        self.anchor_row
    }

    /// Currently selected command, if the menu is not empty.
    #[must_use]
    pub fn selected(&self) -> Option<&CommandItem> {
        self.items.get(self.cursor)
    }

    /// Moves the selection up one item.
    pub fn move_up(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    /// Moves the selection down one item.
    pub fn move_down(&mut self) {
        let last = self.items.len().saturating_sub(1);
        self.cursor = self.cursor.saturating_add(1).min(last);
    }

    /// Moves the selection to the first item.
    pub fn move_home(&mut self) {
        self.cursor = 0;
    }

    /// Moves the selection to the last item.
    pub fn move_end(&mut self) {
        self.cursor = self.items.len().saturating_sub(1);
    }
}

#[cfg(test)]
mod tests {
    use rcommander_config::KeyProfile;

    use super::*;

    fn keymap() -> Keymap {
        Keymap::for_profile(KeyProfile::Default)
    }

    #[test]
    fn all_keymap_actions_are_listed_with_shortcuts() {
        let keymap = keymap();
        let items = all_command_items(&keymap);

        assert_eq!(items.len(), keymap.bindings().len());
        let sort = items
            .iter()
            .find(|item| item.action == Action::CycleSort)
            .expect("cycle sort is bound");
        assert_eq!(sort.label, "cycle sort");
        assert_eq!(sort.shortcut, "Alt+S");
        let pause = items
            .iter()
            .find(|item| item.action == Action::PauseTransfer)
            .expect("pause transfer is bound");
        assert_eq!(pause.label, "pause transfer");
        assert_eq!(pause.shortcut, "Alt+Shift+S");
        let resume = items
            .iter()
            .find(|item| item.action == Action::ResumeTransfer)
            .expect("resume transfer is bound");
        assert_eq!(resume.label, "resume transfer");
        assert_eq!(resume.shortcut, "Alt+Shift+R");

        let labels: Vec<String> = items.iter().map(|item| item.label.clone()).collect();
        let mut sorted = labels.clone();
        sorted.sort_by_key(|label| label.to_lowercase());
        assert_eq!(labels, sorted);
    }

    #[test]
    fn fuzzy_matching_accepts_ordered_subsequences_case_insensitively() {
        assert!(fuzzy_score("sp", "switch panel").is_some());
        assert!(fuzzy_score("SWP", "switch panel").is_some());
        assert!(fuzzy_score("", "switch panel") == Some(0));
        assert!(fuzzy_score("xyz", "switch panel").is_none());
        assert!(fuzzy_score("ps", "switch panel").is_none());
    }

    #[test]
    fn fuzzy_matching_prefers_consecutive_and_word_start_matches() {
        let consecutive = fuzzy_score("swi", "switch panel").expect("matches");
        let scattered = fuzzy_score("sip", "switch panel").expect("matches");
        assert!(consecutive > scattered);
    }

    #[test]
    fn filtering_and_editing_query_reset_the_selection() {
        let mut palette = CommandPalette::new(all_command_items(&keymap()));
        palette.move_down();
        palette.move_down();
        assert_eq!(palette.cursor(), 2);

        palette.push_char('s');
        palette.push_char('o');
        assert_eq!(palette.query(), "so");
        assert_eq!(palette.cursor(), 0);
        let visible = palette.visible();
        assert!(!visible.is_empty());
        assert!(
            visible
                .iter()
                .all(|item| fuzzy_score("so", &item.label).is_some())
        );

        palette.pop_char();
        assert_eq!(palette.query(), "s");
        palette.pop_char();
        assert_eq!(palette.query(), "");
        assert_eq!(palette.visible().len(), keymap().bindings().len());
    }

    #[test]
    fn navigation_clamps_to_filtered_results() {
        let mut palette = CommandPalette::new(all_command_items(&keymap()));

        palette.move_up();
        assert_eq!(palette.cursor(), 0);
        palette.move_end();
        let last = palette.visible().len() - 1;
        assert_eq!(palette.cursor(), last);
        palette.move_down();
        assert_eq!(palette.cursor(), last);

        palette.push_char('z');
        palette.push_char('z');
        palette.push_char('q');
        assert!(palette.visible().is_empty());
        assert!(palette.selected().is_none());
        palette.move_end();
        palette.move_down();
        assert_eq!(palette.cursor(), 0);
    }

    #[test]
    fn selected_returns_the_filtered_command() {
        let mut palette = CommandPalette::new(all_command_items(&keymap()));
        palette.push_char('s');
        palette.push_char('o');
        palette.push_char('r');
        palette.push_char('t');

        let selected = palette.selected().expect("sort action matches");
        assert_eq!(selected.action, Action::CycleSort);
    }

    #[test]
    fn context_items_include_entry_actions_and_panel_actions() {
        let keymap = keymap();
        let entry = entry_context_items(&keymap);
        assert!(entry.iter().any(|item| item.action == Action::Open));
        assert!(entry.iter().any(|item| item.action == Action::FileInfo));
        assert!(
            entry
                .iter()
                .any(|item| item.action == Action::ToggleSelection)
        );

        let panel = panel_context_items(&keymap);
        assert!(!panel.iter().any(|item| item.action == Action::Open));
        assert!(panel.iter().any(|item| item.action == Action::QuickFilter));
        assert!(
            panel
                .iter()
                .any(|item| item.action == Action::ShowFavorites)
        );
    }

    #[test]
    fn context_menu_navigation_clamps_and_selects() {
        let mut menu = ContextMenu::new(entry_context_items(&keymap()), 12, 5);

        assert_eq!(menu.anchor_column(), 12);
        assert_eq!(menu.anchor_row(), 5);
        menu.move_up();
        assert_eq!(menu.cursor(), 0);
        menu.move_down();
        assert_eq!(
            menu.selected().map(|item| item.action),
            Some(Action::ToggleSelection)
        );
        menu.move_end();
        let last = menu.items().len() - 1;
        assert_eq!(menu.cursor(), last);
        menu.move_down();
        assert_eq!(menu.cursor(), last);
        menu.move_home();
        assert_eq!(menu.cursor(), 0);
    }
}
