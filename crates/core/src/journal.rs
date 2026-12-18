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

/// Journal uchovává jen poslední operaci.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Journal {
    /// Last entry, None if empty
    entry: Option<JournalEntry>,
}

impl Journal {
    /// Vytvoř nové prázdné journal.
    pub fn new() -> Self {
        Self { entry: None }
    }

    /// Uložit operaci do journalu.
    /// Volat po úspěšném provedení rename nebo copy.
    pub fn record(
        &mut self,
        undo_type: UndoType,
        target_path: PathBuf,
        original_name: Option<String>,
    ) {
        self.entry = Some(JournalEntry {
            undo_type,
            target_path,
            original_name,
        });
    }

    /// Zkontroluj, zda je v journalu něco k undo.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        self.entry.is_some()
    }

    /// Proveď undo poslední operace.
    /// Vrací `Ok(())` na úspěch, `Err(String)` na chybu.
    /// Po úspěšném undo je journal prázdný.
    pub fn undo(&mut self) -> Result<(), String> {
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
}
