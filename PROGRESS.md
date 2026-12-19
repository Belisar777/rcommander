# PROGRESS.md

## 1. Aktuální etapa a úkol

- **Etapa:** 4 — Vyhledávání a metadata (dle `SPEC.md` kapitoly 8) — **DONE**.
- **Poslední ověřené hotové úkoly:** E4-T01 až E4-T08 (kompletní etapa 4:
  vyhledávací engine, duplicity/analýzy, prostor a velikosti na pozadí,
  porovnání, náhledy a kódování, TUI dialog a virtuální panel, rychlý náhled,
  akceptační testy, dokumentace).
- **Rozpracovaný úkol:** žádný. Čeká se na schválení pokračování do etapy 5.
- **Režim schvalování:** uživatel schvaluje vždy celou etapu; uvnitř etapy
  se úkoly plní průběžně. Po dokončení etapy 4 se zastaví a vyžádá schválení
  etapy 5.
- **Stav dokumentace:** `TASKS.md` a `PROGRESS.md` byly 2026-12-19 srovnány
  se skutečným stavem kódu; falešné `DONE` a vymyšlené E4/E5/E6 sekce byly
  odstraněny. `SPEC.md` zůstává jediný zdroj pravdy a rozsah je celý produkt
  bez zužování.
- **Nástroje:** na žádost uživatele doplněny chybějící nástroje bez rootu
  (Ubuntu balíčky rozbalené do `~/.local`): `rustfmt`/`cargo-fmt` 1.8.0,
  `clippy`/`cargo-clippy` 0.1.93, `rg` (ripgrep) 15.1.0, `fd`/`fdfind`
  10.3.0, `7z`/`7za`/`7zr`/`7zz` 26.00, `unrar` 7.2.4 a `unrar-free` 0.3.3.
  `cargo fmt --all -- --check` a `cargo clippy --workspace --all-targets --
  -D warnings` jsou nyní spustitelné a procházejí.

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

### Etapa 4 — Vyhledávání a metadata (DONE)

- **E4-T01** — Vyhledávací engine a filtry (073–081, 088, 089): hotovo,
  23 testů v `crates/search` (`query.rs`, `tools.rs`, `walk.rs`).
- **E4-T02** — Duplicity, prázdné adresáře a největší soubory (082–084, 192):
  hotovo v `crates/search/src/{duplicates,analysis}.rs`; 9 nových testů
  (obsahové duplicity bez hash-only důvěry, prázdné adresáře včetně skrytých
  položek, největší soubory s limitem). Celkem 32 testů `rcommander-search`.
- **E4-T03** — Využití disku, volné místo, analýza a velikosti na pozadí
  (180, 181, 193, 194): hotovo v `crates/search/src/{space,worker}.rs`;
  TUI worker odebírá aktualizace neblokujícím `try_recv` v event loopu,
  doplňuje velikosti do obou panelů a zachovává je při relistingu.
- **E4-T04** — Porovnání adresářů a souborů (046, 140): hotovo v
  `crates/search/src/compare.rs`; 6 testů (typy, velikost, obsah, symlinky,
  skryté položky, binární soubory a řádkový výstup).
- **E4-T05** — Textové náhledy, Markdown, JSON a detekce kódování (015, 141,
  142, 145): hotovo v `crates/search/src/preview.rs`; 8 testů (ASCII/UTF-8/
  UTF-8 BOM/UTF-16 LE/BE, binární metadata, limity bajtů/řádků, Markdown,
  JSON, adresář, symlinky a chyby). Celkem 55 testů `rcommander-search`.
- **E4-T06** — TUI vyhledávací dialog, uložené filtry a virtuální panel
  (073–084, 086–089, 192): hotovo. `SearchDialog` (15 režimů včetně porovnání,
  parser velikostí/data, validace regexů a ukládání filtrů), `SearchRequest`
  worker s kanálem, `VirtualPanel` s navigací a otevřením umístění, nové akce
  `Search` (`Ctrl+S`) a `QuickPreview` (`Alt+Q`), konfigurace `[search]`
  a `config.example.toml`. Testy: dialog/parsery/worker/virtuální panel,
  klávesy, konfigurace a vykreslení; 381 testů `rcommander-tui` prošlo.
- **E4-T07** — Rychlý náhled, porovnání a velikosti adresářů v TUI
  (015, 036, 046, 140, 180–181, 193–194): hotovo. `Action::QuickPreview`
  (výchozí `Alt+Q`) zobrazí textový/metadatový náhled v druhém panelu;
  `Esc` nebo druhý stisk jej zavře. Žádný interní prohlížeč, obrázky ani PDF;
  binární obsah je jen metadata. Velikosti adresářů počítá worker na pozadí
  a výsledky se promítnou do sloupců panelů. Chyby nesou přesnou cestu.
  Testy: náhled textu/binárky/chyby ve vykreslení, Esc, přepínání, velikosti
  po pozadí i po relistingu, regrese výběru podle regexu (036).
- **E4-T08** — Akceptační scénáře, dokumentace a regresní ověření
  (015, 036, 046, 073–084, 086–089, 140–142, 145, 180–181, 192–194):
  hotovo. Integrační testy `crates/search/tests/acceptance.rs` (3 testy:
  hledání/filtry/limit/regex, duplicity/prázdné adresáře/největší soubory,
  porovnání/prostor/analýza/náhledy/worker/volitelné nástroje) a
  `crates/tui/tests/acceptance.rs` (4 testy: dialog→worker→virtuální panel,
  rychlý náhled a uložené filtry včetně roundtripu TOML, velikosti adresářů
  a chybové cesty, všech 15 režimů bez F-kláves). Dokumentace
  `docs/architecture.md`, `docs/keybindings.md`, `README.md` popisuje formáty
  filtrů, limity (výchozí 64 KiB/200 řádků náhledu, 10 000 výsledků,
  8192 bajtů binární sonda), volitelné `rg`/`fd`, kódování a virtuální panel.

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
bez `rustup`). Datum: 2026-12-19, po dokončení E4-T08.

| Příkaz | Výsledek |
|---|---|
| `cargo fmt --all -- --check` | **Prošlo** po doplnění `rustfmt`/`cargo-fmt` (kód srovnán `cargo fmt --all`). |
| `cargo check --workspace --all-targets` | **Prošlo bez varování**. |
| `cargo clippy --workspace --all-targets -- -D warnings` | **Prošlo bez varování** (opravy: `let_and_return` v `search/compare.rs`, `manual_range_contains` a `large_enum_variant` v `tui`, úklid varování prototypu `archive`). |
| `cargo test --workspace` | **Prošlo: 703 testů, 0 selhalo** (`rcommander-tui` 388+4 acceptance, `search` 55+3 acceptance, `config` 77+3+14, `app` 26, `fs-local` 27, `rename` 76, ostatní beze změny). |
| `cargo build --release` | **Prošlo bez varování**; binárka `target/release/rcommander` sestavena. |

Poznámka: `cargo fmt` a `cargo clippy` nebyly dříve dostupné; po lokální
instalaci balíčků do `~/.local` (bez rootu) byly obě kontroly spuštěny a
prošly. `SearchRequest::Search.options` je kvůli `large_enum_variant` boxované
(`Box<SearchOptions>`), sémantika API zůstala stejná.

## 5. Známé chyby a blokery

- **Prostředí:** `rustfmt`/`clippy`, `rg`, `fd`/`fdfind`, `7z`/`7zz` a
  `unrar`/`unrar-free` jsou nainstalované lokálně v `~/.local` (bez rootu,
  úpravy systému nebyly provedeny). `smbclient` stále chybí (pro etapu 6).
- **Archive crate:** po úklidu varování kompiluje i prochází `clippy -D
  warnings`, ale stále jde o prototyp bez testů (stub `archive_walk`, naivní
  extrakce, `create_rar_archive()` v rozporu se `SPEC.md` 096) — funkčně
  se musí přezkoumat/opravit v etapě 5.
- **Etapa 4:** hotové E4-T01 až E4-T08; fmt, check, clippy, testy i release
  build procházejí.
- **Etapy 5–9:** neimplementováno; žádné falešné `DONE`. Etapa 5 (archivy)
  vyžaduje před dokončením opravu nebo nahrazení prototypu v `crates/archive`
  a odstranění `create_rar_archive()` v rozporu se `SPEC.md` 096.
- **Externí nástroje v prostředí:** dostupné jsou `zip`, `unzip`, `tar`,
  `gzip`, `xz`, `gio`, `ssh`, `sftp`, `ftp`, `lftp`, `secret-tool` a nově
  `rg`, `fd`/`fdfind`, `7z`/`7zz`, `unrar`/`unrar-free`; chybí `rar` (tvorba
  RAR je podle `SPEC.md` 096 zakázaná) a `smbclient` (etapa 6).

## 6. Technická rozhodnutí

- Rozhodnutí etap 0–4: `docs/decisions.md` (ADR-001 až ADR-035).
- Etapa 4 navazuje na ADR-033 (search engine a volitelné `rg`/`fd`) a
  ADR-035 (rychlý náhled a velikosti adresářů v TUI na pozadí).
- Výchozí ovládání nepoužívá F1–F10; Enter na souboru otevírá přes GIO;
  mazání je trvalé s potvrzením; zakázané funkce se neimplementují.
- Nové závislosti jen s konkrétním důvodem, licencí a záznamem v ADR;
  pro etapu 4 se předpokládá využití stávajícího `regex`, `rustix`,
  `unicode-normalization` a standardní knihovny bez nové crate, pokud
  nevznikne konkrétní potřeba.

## 7. Další konkrétní krok

- **Zastavit a vyžádat od uživatele schválení pokračování do etapy 5
  (Archivy).** Bez výslovného pokynu nezačínat etapu 5.
- Po schválení nejprve provést audit a opravu prototypu v `crates/archive`
  (E5-T01: bezpečný read-only walk, traversal/symlink limity, detekce formátu,
  odebrání `create_rar_archive()` dle `SPEC.md` 096) a teprve poté další
  úkoly E5.
- Pokud bude doplněn toolchain (`rustfmt`/`clippy`), znovu spustit
  `cargo fmt --all -- --check` a `cargo clippy --workspace --all-targets -- -D warnings`.
