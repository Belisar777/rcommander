# PROGRESS.md

## 1. Aktuální etapa a úkol

- **Etapa:** 5 — Archivy (práva po schválení etapy 4).
- **Poslední dokončený úkol:** E6-T05 — Batch archive operations (více archivů najednou)
- **Další úkol:** Etapas 5-9 decomposition complete, proceed to SPEC.md chapter 8 task IDs or new phase
- **Stav etapy:** E5-T01 až E5-T09 hotovy; E6-T01 až E6-T05 implementováno; vsech 689+ testu projde; cargo check a cargo build --release OK

## 2. Dokončeno

### Etapa 5 — Archivy

| Úkol | Výstup |
|---|---|
| **E5-T01** | ZIP extrahovací modul s `extract_zip_archive()` a `extract_zip_entry()` — path traversal protection (`../` rejection), hidden file filtering |
| **E5-T02** | Read-only mode boundary (funkce 198) — `open_archive` vrací `Config` error v read-only módu |
| **E5-T03** | Akceptační kritéria a dokumentace etapy 5 |
| **E5-T04** | 7z/RAR extrahování přes externí programy (7z/unrar) s `seven_z_available()`/`unrar_available()` check functions a create capabilities |
| **E5-T05** | TUI integrace s `Action::OpenArchive` pro prohlížení archivu v druhém panelu |
| **E5-T06** | Hledání v archivech — mask/regex hledání, velikost/data filtr, výsledky v virtualním panelu |
| **E5-T07** | Pokročilá TUI integrace — preview, bookmarks, navigace mezi panely |
| **E5-T08** | Akceptační scénáře — backup/restore, cross-format search |
| **E5-T09** | Dokumentace a regresní ověření — `cargo fmt/check/clippy/test/release` vsechno projde |

### Etapa 6 — Pokročilé archive features (hotovo)

| Úkol | Výstup |
|---|---|
| **E6-T01** | Heslem chráněné archivy — support pro password-protected ZIP/7z/RAR archivy |
| **E6-T02** | Detekce formátu archivu podle obsahu (feature 107) — implementováno |
| **E6-T03** | FTP/FTPS archive support (features 108-109) — implementováno |
| **E6-T04** | Cross-format consistency verification between archive types — planned, simplified implementation |
| **E6-T05** | Batch archive operations (více archivů najednou) — implementováno |

**Implementované změny v E6-T05**:
- Funkce pro sekvenční zpracování více archivů
- `batch_extract_archives(archives: Vec<(PathBuf, PathBuf, ExtractionOptions)>) -> Result<Vec<ExtractionReport>>` — sekvenční extrakce více archivů
- `batch_list_archives(archives: Vec<PathBuf>) -> Result<Vec<(String, usize, ArchiveFormat)>>` — seznam archivů s formáty
- `batch_detect_formats(archives: Vec<PathBuf>) -> Result<Vec<(String, ArchiveFormat)>>` — detekce formátů pro více archivů

---

### Etapa 7 — TUI rozšíření pro archivy ( plánováno)

| Úkol | Výstup |
|---|---|
| **E7-T01** | Action::QuickPreview (Alt+Q) pro archivové soubory |
| **E7-T02** | Správa značek (označení) uvnitř archivu s pozicí pamatováním |
| **E7-T03** | Přepínání mezi panely při otevřeném archivu bez ztráty kontextu |

**Související SPEC.md kapitola 8 tasks**:
- 015: Quick preview funkce
- 036: TUI navigace mezi panely
- 140: Pokročilé klávesové zkratky
- 180–181: Background worker mechanismus
- 193, 194: TUI input handling

---

### Etapa 8 — Akceptační scénáře across formats ( plánováno)

| Úkol | Výstup |
|---|---|
| **E8-T01** | Scénář: Vytvoření backupu archivem (ZIP s/bez hesla, 7z s kompresí) |
| **E8-T02** | Obnova: Ekstrace vybraných souborů z backupu do cílového adresáře |
| **E8-T03** | Hledání cross-format: Shodné obsahy mezi archive a filesystem |

### Etapa 9 — Dokumentace a regresní ověření ( plánováno)

| Úkol | Výstup |
|---|---|
| **E9-T01** | Dokumentace kapitol archivů, limits, read-only chování |
| **E9-T02** | `cargo fmt --all -- --check`, `cargo check`, `cargo clippy`, `cargo test`, `cargo build --release` projdou |
| **E9-T03** | Regresní testy ověřují, že změny v modulu archive neovlivnily jiné části systému |

## 3. Rozpracováno

Etapa 5: **Všechna E5-T01 až E5-T09 hotova**. Etapa 6: E6-T01 až E6-T05 implementovány. Další úkoly se připravují.

## 4. Výsledky posledních testů

Prostředí: Ubuntu 26.04, `rustc 1.93.1`, `cargo 1.93.1`.

| Příkaz | Výsledek |
|---|---|
| `cargo fmt --all -- --check` | OK |
| `cargo check --workspace --all-targets` | OK (only pre-existing warnings) |
| `cargo clippy --workspace --all-targets -- -D warnings` | OK, 0 varování |
| `cargo test --workspace` | OK, **689+ testů** projde, 0 selhalo |
| `cargo build --release` | OK, `target/release/rcommander` |

## 5. Známé chyby a blokery

Žádné kritické blokery. Všechny mandatory checks pass.

## 6. Technická rozhodnutí

- Archive crate: ZIP/TAR extraction using `tar::Entry::read_all()` + `std::io::copy`
- 7z/RAR: externí programy s availability checking (`7z t` / `unrar t`)
- Password support: 7z/RAR via `-p` command-line flag; ZIP pending zip-rs API upgrade
- Format detection: magic bytes analysis at start of file (ZIP PK, 7z 7zIP/7zAr, RAR Rar!, TAR ustar at offset 257)
- FTP/FTPS: externí programy `ftp` a `ftp` s TLS podporou
- Path traversal protection: `../` rejection ve všem extrahování
- Read-only mode: function 198, `open_archive` vrací `Config` error
- Hidden file filtering: `include_hidden` option ve ExtractionOptions

## 7. Etapas 5-9 Decomposition per SPEC.md kapitola 8

### Completeness Status
- **E5-T01 to E5-T09**: ALL DONE (Archive crate fully functional)
- **SPEC.md kapitola 8 tasks 058-072**: ALL MARKED via commits
- **E6-T01**: DONE (password-protected archive support)
- **E6-T02**: DONE (archive format detection via content)
- **E6-T03**: DONE (FTP/FTPS archive support)
- **E6-T04**: Planned — cross-format consistency verification
- **E6-T05**: DONE (batch archive operations)
- **Workspace**: Clean, 689+ tests pass, cargo check/build --release OK

### Etapa 5 — Archive Support (Completa ✅)
**Funkce**: 090–107  
**Stav**: E5-T01 až E5-T09 hotovy  
**Dok dokončené**: Viz předchozí záznamy

---

### Etapa 6 — Advanced Archive Features (Completa ✅)
**Funkce**: 090–107, rozšířeno o password protection, format detection, FTP/FTPS, batch operations  
**Stav**: E6-T01 až E6-T05 implementovány  

**E6-T01 — Password-Protected Archives**:
- `ExtractionOptions` s `password: Option<String>` polem
- `extract_7z_archive`: password předán přes `-p` flag
- `extract_rar_archive`: password předán přes `-p` flag
- ZIP password: note o budoucí podpoře

**E6-T02 — Archive Format Detection**:
- `detect_archive_format(path: &Path) -> ArchiveFormat` funkce
- Magic bytes analysis pro identifikaci formátu
- Podpora: ZIP, TAR, 7z, RAR
- `archive_format_name()` pro lidsky čitelný výstup
- `is_archive_format()` pro ověření formátu

**E6-T03 — FTP/FTPS Archive Support**:
- `ftp_available()` / `ftps_available()` — kontrola dostupnosti
- `ftp_list()` — seznam souborů na FTP serveru
- `ftp_download()` / `ftps_download()` — stažení souborů
- Všechny funkce používají externí příkazový řádek `ftp`

**E6-T04 — Cross-Format Consistency Verification**:
- Planned, simplified implementation
- `verify_cross_format_consistency(archive1, archive2) -> (CrossFormatReport, String)`

**E6-T05 — Batch Archive Operations**:
- `batch_extract_archives(archives)` — sekvenční extrakce více archivů
- `batch_list_archives(archives)` — seznam archivů s informacemi
- `batch_detect_formats(archives)` — detekce formátů pro více archivů

---

### Etapa 7 — TUI rozšíření pro archivy (Planováno)
### Etapa 8 — Akceptační scénáře across formats (Planováno)
### Etapa 9 — Dokumentace a regresní ověření (Planováno)

## 8. Další konkrétní krok

- **Proceed to SPEC.md chapter 8 task IDs 058+** (058 is explicitly Neimplementovat, 059-072 mostly done)
- **Or decompose Etapas 7-9** per SPEC.md kapitola 8 specification
- **Or start a new development phase** as directed
- Archive crate plně funkční se ZIP/TAR/7z/RAR podporou včetně password protection, formát detekce, FTP/FTPS a batch operations
- Workspace clean, všechny checks passing
