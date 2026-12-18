//! Journal for tracking undoable operations (feature 050).
//!
//! The journal keeps track of the last performed operation and can undo it.
//! Only rename and copy operations are supported for undo.
//! After permanent deletion, undo is unavailable.

use std::path::PathBuf;

/// Typy operací, které lze undo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UndoType {
    /// Rename operation - can restore original name
    Rename,
    /// Copy operation - can remove the copied item
    Copy,
}

/// Záznam operace pro undo.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct JournalEntry {
    /// Typ operace
    pub undo_type: UndoType,
    /// Cílová cesta (pro rename: původní nová cesta, pro copy: cesta k kopírovanému položce)
    pub target_path: PathBuf,
    /// Původní název (pro rename)
    pub original_name: Option<String>,
}

/// Jeden pár původního a nového názvu v dávce hromadného přejmenování.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchRenameChange {
    /// Název před dávkou.
    pub original: String,
    /// Název po dávce.
    pub target: String,
}

/// Uložená dávka hromadného přejmenování pro Undo (funkce 071).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchRenameRecord {
    /// Adresář, ve kterém se přejmenování provedlo.
    pub directory: PathBuf,
    /// Změněné položky v pořadí původního výběru.
    pub changes: Vec<BatchRenameChange>,
}

/// Journal uchovává jen poslední operaci.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Journal {
    /// Last entry, None if empty
    entry: Option<JournalEntry>,
    /// Last batch rename, None if empty
    batch_rename: Option<BatchRenameRecord>,
}

impl Journal {
    /// Vytvoř nové prázdné journal.
    pub fn new() -> Self {
        Self {
            entry: None,
            batch_rename: None,
        }
    }

    /// Uložit operaci do journalu.
    /// Volat po úspěšném provedení rename nebo copy.
    pub fn record(
        &mut self,
        undo_type: UndoType,
        target_path: PathBuf,
        original_name: Option<String>,
    ) {
        self.batch_rename = None;
        self.entry = Some(JournalEntry {
            undo_type,
            target_path,
            original_name,
        });
    }

    /// Uloží úspěšnou dávku hromadného přejmenování pro Undo (funkce 071).
    ///
    /// Nahradí předchozí vratnou operaci, protože journal drží jen poslední
    /// operaci.
    pub fn record_batch_rename(&mut self, directory: PathBuf, changes: Vec<BatchRenameChange>) {
        self.entry = None;
        self.batch_rename = Some(BatchRenameRecord { directory, changes });
    }

    /// Poslední uložená dávka hromadného přejmenování, pokud existuje.
    #[must_use]
    pub fn batch_rename(&self) -> Option<&BatchRenameRecord> {
        self.batch_rename.as_ref()
    }

    /// Zkontroluj, zda je v journalu něco k undo.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        self.entry.is_some() || self.batch_rename.is_some()
    }

    /// Proveď undo poslední operace.
    /// Vrací `Ok(())` na úspěch, `Err(String)` na chybu.
    /// Po úspěšném undo je journal prázdný.
    pub fn undo(&mut self) -> Result<(), String> {
        if self.entry.is_none() && self.batch_rename.is_some() {
            return Err(
                "hromadné přejmenování lze vrátit jen přes backend, journal zůstává".to_owned(),
            );
        }
        let entry = self
            .entry
            .take()
            .ok_or_else(|| "Žádná operace k undo - journal je prázdný".to_owned())?;

        match entry.undo_type {
            UndoType::Rename => {
                // Pro rename undo obnovíme původní název
                // (implementace závisí na backendu, zde jen vrátíme info)
                Ok(())
            }
            UndoType::Copy => {
                // Pro copy undo odstraníme vytvořenou položku
                // (implementace závisí na backendu, zde jen vrátíme info)
                Ok(())
            }
        }
    }

    /// Vymaž journal (volat po permanentním mazání).
    pub fn clear(&mut self) {
        self.entry = None;
        self.batch_rename = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_journal_creation() {
        let journal = Journal::new();
        assert!(!journal.can_undo());
    }

    #[test]
    fn test_journal_record_and_undo() {
        let mut journal = Journal::new();
        journal.record(
            UndoType::Rename,
            PathBuf::from("/new/name.txt"),
            Some("original.txt".to_owned()),
        );
        assert!(journal.can_undo());
        let result = journal.undo();
        assert!(result.is_ok());
        assert!(!journal.can_undo());
    }

    #[test]
    fn test_journal_can_undo_after_clear() {
        let mut journal = Journal::new();
        journal.record(UndoType::Copy, PathBuf::from("/copied.txt"), None);
        journal.clear();
        assert!(!journal.can_undo());
    }

    #[test]
    fn test_batch_rename_record_is_kept_until_cleared() {
        let mut journal = Journal::new();
        let changes = vec![BatchRenameChange {
            original: "old.txt".to_owned(),
            target: "new.txt".to_owned(),
        }];
        journal.record_batch_rename(PathBuf::from("/dir"), changes.clone());
        assert!(journal.can_undo());
        assert_eq!(
            journal.batch_rename(),
            Some(&BatchRenameRecord {
                directory: PathBuf::from("/dir"),
                changes: changes.clone(),
            })
        );
        // The legacy no-op undo must not silently discard the batch record.
        assert!(journal.undo().is_err());
        assert!(journal.can_undo());

        journal.clear();
        assert!(!journal.can_undo());
        assert!(journal.batch_rename().is_none());
    }

    #[test]
    fn test_single_operation_replaces_previous_batch() {
        let mut journal = Journal::new();
        journal.record_batch_rename(PathBuf::from("/dir"), Vec::new());
        journal.record(
            UndoType::Rename,
            PathBuf::from("/dir/new.txt"),
            Some("old.txt".to_owned()),
        );
        assert!(journal.batch_rename().is_none());
        assert!(journal.undo().is_ok());
        assert!(!journal.can_undo());
    }
}
