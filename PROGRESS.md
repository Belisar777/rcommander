# PROGRESS.md

## 1. Aktuální etapa a úkol

- **Etapa:** 4 — Vyhledávání a metadata (dle `SPEC.md` kapitoly 8).
- **Poslední ověřené hotové úkoly:** E4-T02, E4-T04 (porovnání) a E4-T05
  (textové náhledy, Markdown/JSON jako zdroj, metadata, kódování).
- **Rozpracovaný úkol:** E4-T03 — `space.rs` a `worker.rs` hotové (9 testů); aplikace výsledků workeru v TUI zbývá do E4-T07.
- **Režim schvalování:** uživatel schvaluje vždy celou etapu; uvnitř etapy
  se úkoly plní průběžně. Po dokončení etapy 4 se zastaví a vyžádá schválení
  etapy 5.
- **Stav dokumentace:** `TASKS.md` a `PROGRESS.md` byly 2026-12-19 srovnány
  se skutečným stavem kódu; falešné `DONE` a vymyšlené E4/E5/E6 sekce byly
  odstraněny. `SPEC.md` zůstává jediný zdroj pravdy a rozsah je celý produkt
  bez zužování.

## 2. Dokončeno

### Etapa 0 — Kostra (DONE)

- Workspace devíti vrstev, typované chyby, minimální CLI s logováním,
  repozitářová hygiena, testovací fixtures a CI.

### Etapa 1 — TUI + konfigurace (DONE)

- Funkce 001–010, 012–013, 016, 020, 022, 147–154, 156–157, 162, 164.
- TOML schéma, validace, XDG načtení a bezpečný reload API, keymapy s profily
  a detekcí konfliktů, dvoupanelové TUI, navigace, řazení, sloupce, rychlý
  filtr, historie, oblíbené, info o souboru, paleta, kontextová nabídka
  a konfigurační dialog. Poznámka: TUI automaticky nenaslouchá změnám
  `config.toml`, reload API existuje.

### Etapa 2 — Lokální soubory (DONE)

- Funkce 023–027, 030, 032–044, 049–050, 132, 202.
- Read-only lokální backend, výpis/metadata, navigace, výběr maskou/regexem,
  vytváření, přejmenování s kolizemi, bezpečné kopírování a přesun, trvalé
  mazání s potvrzením, symbolické a pevné odkazy, chmod/chown, schránka,
  Undo poslední vratné operace, GIO otevření, externí editor, potvrzené
  spuštění.

### Etapa 3 — Hromadné přejmenování (DONE)

- Funkce 051–057, 059–065, 070–072.
- Pravidla přejmenování, náhled, detekce kolizí a duplicit, plán přes dočasné
  názvy včetně cyklu A ↔ B, rollback při chybě, TUI dialog a Undo dávky.

### Etapa 4 — Vyhledávání a metadata (rozpracováno)

- **E4-T01** — Vyhledávací engine a filtry (073–081, 088, 089): hotovo,
  23 testů v `crates/search` (`query.rs`, `tools.rs`, `walk.rs`).
- **E4-T02** — Duplicity, prázdné adresáře a největší soubory (082–084, 192):
  hotovo v `crates/search/src/{duplicates,analysis}.rs`; 9 nových testů
  (obsahové duplicity bez hash-only důvěry, prázdné adresáře včetně skrytých
  položek, největší soubory s limitem). Celkem 32 testů `rcommander-search`.
- **E4-T03** — Využití disku, volné místo, analýza a velikosti na pozadí
  (180, 181, 193, 194): engine v `crates/search/src/{space,worker}.rs`
  hotový včetně kanálu a `statvfs`; aplikace výsledků v TUI zbývá.
- **E4-T04** — Porovnání adresářů a souborů (046, 140): hotovo v
  `crates/search/src/compare.rs`; 6 testů (typy, velikost, obsah, symlinky,
  skryté položky, binární soubory a řádkový výstup).
- **E4-T05** — Textové náhledy, Markdown, JSON a detekce kódování (015, 141,
  142, 145): hotovo v `crates/search/src/preview.rs`; 8 testů (ASCII/UTF-8/
  UTF-8 BOM/UTF-16 LE/BE, binární metadata, limity bajtů/řádků, Markdown,
  JSON, adresář, symlinky a chyby). Celkem 55 testů `rcommander-search`.
- **E4-T06 až E4-T08**: TODO. Chybí TUI vyhledávací dialog, virtuální panel,
  uložené filtry a rychlý náhled.

### Etapa 5 — Archivy (prototyp, NEHOTOVO)

- V `crates/archive` je z dřívějška rozpracovaný prototyp: naivní TAR/ZIP
  extrakce, stub `archive_walk`, neúplné vytváření TARu, chybějící limity,
  symlink ochrany, formáty TAR.GZ/TAR.XZ, hesla, detekce formátu a TUI
  integrace. `create_rar_archive()` vytváří RAR, což odporuje `SPEC.md` 096.
- Žádné testy v `rcommander-archive`; při `cargo check` 23 varování.
- Prototyp není považován za hotovou etapu 5; bude přezkoumán/opraven
  v etapě 5 podle skutečného `SPEC.md`.

### Etapy 6–9

- Nezačato. `crates/fs-remote` je prázdný; chybí vzdálené backends, fronty,
  synchronizace, read-only vynucení, shell integrace, Git status, sudo/polkit,
  relace, výkonové ověření a finální dokumentace.

## 3. Rozpracováno

- Žádný aktivní úkol mimo přípravu etapy 4.
- Předchozí necommitnutá práce na `QuickPreview` v `crates/config/src/keymap.rs`
  a `crates/tui/src/app.rs` byla 2026-12-19 po schválení uživatele zazálohována
  do `/tmp/opencode/rcommander-wip-20261219/worktree.patch` (včetně kopií
  souborů) a vrácena ze stromu, protože byla syntakticky rozbitá a funkci
  neimplementovala. Do repozitáře není začleněna.

## 4. Výsledky posledních testů

Prostředí: Linux, `rustc 1.93.1`, `cargo 1.93.1` (build ze zdrojového tarballu,
bez `rustup`). Datum: 2026-12-19, po obnovení tří souborů do HEAD.

| Příkaz | Výsledek |
|---|---|
| `cargo fmt --all -- --check` | **Nelze spustit** — `error: no such command: fmt` (chybí `cargo-fmt`). |
| `cargo check --workspace --all-targets` | **Prošlo** s varováním: `rcommander-archive` hlásí 23 varování (unused variables, dead code, private bounds, unnecessary mut). |
| `cargo clippy --workspace --all-targets -- -D warnings` | **Nelze spustit** — `error: no such command: clippy` (chybí `cargo-clippy`). |
| `cargo test --workspace` | **Prošlo: 631 testů, 0 selhalo** (součty balíčků: 19+4+3+75+3+14+26+4+76+27+23+357; doc-testy 0). |
| `cargo build --release` | **Prošlo** s 23 varováními archive crate; binárka `target/release/rcommander` sestavena. |

Poznámka: bez nainstalovaných komponent `rustfmt` a `clippy` není možné
ověřit `fmt --check` ani `clippy -D warnings`; v tomto prostředí je nelze
prohlásit za prošlé. Po doplnění toolchainu je nutné je spustit znovu.

## 5. Známé chyby a blokery

- **Prostředí:** chybí `cargo-fmt` a `cargo-clippy`. CI je má nainstalované,
  lokální build ze zdrojového tarballu je nemá.
- **Archive crate:** 23 varování a žádné testy; byl by nečistý i pro
  budoucí `clippy -D warnings` (varování jsou v `walk.rs`, `create.rs`,
  `zip.rs`). Prototyp navíc obsahuje `create_rar_archive()` v rozporu se
  `SPEC.md` 096.
- **Etapa 4:** chybí většina funkcí 015, 046, 080–089, 140–142, 145,
  180–181, 192–194 a TUI integrace.
- **Etapy 5–9:** neimplementováno; žádné falešné `DONE`.
- **Externí nástroje v prostředí:** dostupné jsou `zip`, `unzip`, `tar`,
  `gzip`, `xz`, `gio`, `ssh`, `sftp`, `ftp`, `lftp`, `secret-tool`;
  chybí `7z/7zz`, `unrar/rar`, `rg`, `fd/fdfind`, `smbclient`.

## 6. Technická rozhodnutí

- Rozhodnutí etap 0–4: `docs/decisions.md` (ADR-001 až ADR-034).
- Etapa 4 navazuje na ADR-033 (search engine a volitelné `rg`/`fd`).
- Výchozí ovládání nepoužívá F1–F10; Enter na souboru otevírá přes GIO;
  mazání je trvalé s potvrzením; zakázané funkce se neimplementují.
- Nové závislosti jen s konkrétním důvodem, licencí a záznamem v ADR;
  pro etapu 4 se předpokládá využití stávajícího `regex`, `rustix`,
  `unicode-normalization` a standardní knihovny bez nové crate, pokud
  nevznikne konkrétní potřeba.

## 7. Další konkrétní krok

- Implementovat **etapu 4** průběžně v pořadí E4-T02, E4-T03, E4-T04,
  E4-T05, E4-T06, E4-T07, E4-T08: nejprve čisté moduly v `crates/search`
  (duplicity/analýza, prostor/worker, porovnání, náhledy) s testy, potom
  konfiguraci uložených filtrů, TUI dialog/virtuální panel/rychlý náhled
  a nakonec dokumentaci a regresní ověření celé etapy 4.
- Po dokončení a ověření etapy 4 zastavit a vyžádat schválení pokračování
  do etapy 5.
