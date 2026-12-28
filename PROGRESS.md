# PROGRESS.md

## 1. Aktuální etapa a úkol

- **Etapa:** 8 — Linux integrace (dle `SPEC.md` kapitoly 8) —
  **IN_PROGRESS** (2026-12-28). E8-T01 a E8-T02 jsou **DONE** a
  otestované (funkce 159–161 a 165–168). E8-T03 (169–171, 173) je nyní
  **DONE** po úspěšných povinných kontrolách na Ubuntu. E8-T04 a E8-T05 jsou
  implementované a čekají na společné ověření. E8-T06 je implementovaný
  v uživatelem schváleném minimálním rozsahu a čeká na stejnou kontrolu;
  E8-T07 a E8-T08 zůstávají `TODO`.
  Etapa 7 a etapa 6 jsou **DONE**; volitelné live SFTP/SMB/keyring testy
  v tomto prostředí neběžely kvůli chybějícím serverům/klíčence
  (`#[ignore]`).
- **Poslední ověřený hotový úkol:** E8-T03 — shell a terminál v adresáři
  (funkce 169–171, 173); předtím E8-T02 — integrovaný příkazový řádek,
  historie a doplňování (165–168), E8-T01 (vlastní akce,
  kontextové nabídky a asociace souborů, funkce 159–161), E7-T07
  (akceptační scénáře, dokumentace a regrese etapy 7, funkce 047, 125–126,
  184–190, 197–198), E7-T06 (log operací a režim pouze pro čtení, funkce
  197, 198), E7-T05, E7-T04, E7-T03, E7-T02, E7-T01, E6-T08 a E6-T01 až
  E6-T07, etapa 5 a etapa 4.
- **Rozpracovaný balík:** E8-T04 až E8-T06 zůstává `BLOCKED`. Nový
  `log-cargo.txt` (commit `3fb5d03`) uvádí formátovací rozdíly a dva
  `E0308` v testech T06 (`&TempDir` předaný helperu očekávajícímu `&Path`).
  Check, Clippy a testy se zastavily na kompilaci; release build skončil
  úspěšně, ale testovací cíle neověřil.
- **Další krok:** po commitu oprav spustit na Ubuntu znovu jednou všechny
  povinné kontroly `cargo fmt --all -- --check`, `cargo check --workspace
  --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace` a `cargo build --release`. E8-T07/T08 nezačínat.
- **Režim schvalování:** uživatel výslovně požádal o práci po dvou úkolech
  se souhrnnou kontrolou a následně určil, že se T06 má přidat do stejného
  běhu. E8-T04 až E8-T06 proto tvoří jeden balík; další úkol nezačínat bez
  pokynu.
- **Stav dokumentace:** `TASKS.md` a `PROGRESS.md` byly průběžně srovnávány
  se skutečným stavem kódu; 2026-12-28 byly aktualizovány po dokončení
  E8-T02 (`TASKS.md` etapa 8 `IN_PROGRESS` / E8-T02 `DONE`, `README.md`,
  `docs/architecture.md`, `docs/keybindings.md`, `docs/security.md`,
  `docs/decisions.md` ADR-060). `SPEC.md` zůstává jediný zdroj pravdy
  a rozsah je celý produkt bez zužování.
- **E8-T03 ověřeno:** kompletní výstup je v `log-cargo.txt` (commit
  `dc4db86`). Povinné kontroly na Ubuntu prošly; 1 028 testů prošlo,
  0 selhalo, 7 bylo ignorováno. Falešné programy i PTY obnova TUI jsou
  mezi provedenými testy.
- **E8-T04:** doplněna akce pro příkaz s výběrem a limit 1 024 argumentů.
  `cargo check` prošel; souhrnný workspace test skončil chybou v testu
  E8-T05. Commit `b53a01c` stabilizuje pořadí předávaných cest; log vznikl
  před tímto commitem.
- **E8-T05:** přidán read-only Git status aktivního lokálního adresáře na
  workeru, stavový řádek, ochrana proti zastaralým výsledkům a fake Git testy.
  Check prošel; `reports_clean_and_changed_worktrees` v workspace běhu
  selhal. Log neobsahuje výsledek samostatného opakování.
- **E8-T06:** přidáno zjištění root stavu, jednorázové potvrzení pro chmod/chown
  po `PermissionDenied`, zákaz fallbacku v read-only/root/vzdáleném režimu a
  spuštění sudo přes oddělené argumenty po uvolnění terminálu. Testy používají
  falešné sudo; žádný privilegovaný příkaz se skutečně nespouštěl. Log
  `3fb5d03` našel dvě chyby typů v test helper voláních a formátovací rozdíly;
  opraveno v aktuálním pracovním stromu. Výsledek čeká na nový společný běh.
- **Nástroje (historicky):** na žádost uživatele doplněny chybějící nástroje
  bez rootu
  (Ubuntu balíčky rozbalené do `~/.local`): `rustfmt`/`cargo-fmt` 1.8.0,
  `clippy`/`cargo-clippy` 0.1.93, `rg` (ripgrep) 15.1.0, `fd`/`fdfind`
  10.3.0, `7z`/`7za`/`7zr`/`7zz` 26.00, `unrar` 7.2.4 a `unrar-free` 0.3.3.
  V `log-cargo.txt` `cargo fmt`, Clippy a release build prošly; workspace
  test selhal v jednom testu. Výstup vznikl před commitem `b53a01c`.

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

### Etapa 2 — Lokální soubory (DONE s výhradou)

- Funkce 023–027, 030, 032–044, 049–050, 132, 202.
- Read-only lokální backend, výpis/metadata, navigace, výběr maskou/regexem,
  vytváření, přejmenování s kolizemi, bezpečné kopírování a přesun, trvalé
  mazání s potvrzením, symbolické a pevné odkazy, chmod/chown, GIO otevření,
  externí editor, potvrzené spuštění.
- **Výhrady (audit 2026-12-22):** E2-T11 (schránka) je jen částečná —
  `crates/tui/src/clipboard.rs` používá `wl-copy`/`xclip` místo OSC 52,
  chyby se ignorují a nejsou testy; E2-T12 (Undo) je hotové jen pro dávku
  hromadného přejmenování (`Action::Undo` obsluhuje pouze `batch_rename`),
  běžné přejmenování/kopie se do journalu nezapisují a `Journal::undo` je
  pro ně stub. Obě úlohy jsou v `TASKS.md` vedeny jako částečné/TODO.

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

### Etapa 5 — Archivy (DONE)

- **E5-T01** — Bezpečné čtení archivů a detekce formátu (090–093, 095, 096,
  107): **DONE** (2026-12-20). `crates/archive/src/walk.rs` nyní obsahuje
  magic-byte detekci (ZIP, TAR, TAR.GZ, TAR.XZ, 7z, RAR4/5; neznámý obsah je
  `UnsupportedFormat`), nativní čtení ZIP/TAR/TAR.GZ/TAR.XZ, čtení 7z přes
  `7z l -slt -ba --` a RAR přes `unrar lt -p- --` (program + argumenty bez
  shellu, stdin zavřený, chybějící program je `ExternalProgramNotFound`),
  ověření dostupnosti `7z i`/`unrar -?`, validaci položek (traversal,
  absolutní cesty, NUL, nepodporované typy, escapující symlinky), limity
  `max_items`/`max_total_bytes`/`max_archive_size`, deterministické řazení,
  `archive_entries`/`archive_walk` s `WalkControl::Stop` a ověření všech
  položek před prvním visitor voláním. Sjednoceny duplicitní extrakční typy,
  `ArchiveError::ReadError` nese přesnou cestu, odstraněny zakázané
  `create_rar_archive()` a `CreateFormat::Rar`. Přidány deterministické
  fixture archivy všech šesti formátů (`tests/fixtures/archives/`, validní,
  prázdné, traversal `../../escape`, absolutní cesta, escapující symlink,
  generátor `generate.py`) a 6 unit + 8 integračních testů v
  `rcommander-archive` (včetně falešných skriptů a chybějícího programu).
  ADR-037.
- **E5-T02** — Bezpečná extrakce vybraných položek (090–096, 102, 105, 198):
  **DONE** (2026-12-20). `crates/archive/src/extract.rs` obsahuje jednotný
  bezpečný pipeline pro ZIP/TAR/TAR.GZ/TAR.XZ/7z/RAR: validace všech položek
  a limitů před zápisem, výběr položek, `include_hidden`, `preserve_symlinks`,
  ochranu proti symlinkům v cíli, dočasný soubor ve stejné složce a atomické
  dokončení (hard link bez přepisu / rename při `overwrite`), streamovaný
  limit `max_total_bytes`, režim jen pro čtení (198) a přesné chyby cíle.
  `zip.rs` deleguje na bezpečný pipeline a `lib.rs` exportuje
  `extract_selected_entries`, `ExtractionReport` a `ExtractOutcome`. Přidáno
  14 integračních testů v `crates/archive/tests/extract_archives.rs` a 3 unit
  testy externího extraktoru (chybějící program, selhání bez částečného
  souboru, úspěšné streamování). ADR-038.
- **E5-T03** — Vytváření ZIP, TAR.GZ a 7z (099, 100, 101, 106):
  **DONE** (2026-12-20). `crates/archive/src/create.rs` nahrazuje prototyp:
  nativní TAR/TAR.GZ/ZIP (s volbou komprese 0–9 a AES-256 heslem pro ZIP),
  7z přes ověřený externí `7z a -t7z -mx=... -snl -spd` s vyloučením
  přeskočených symlinků (`-x!`) a `-mhe=on` při hesle, vždy program +
  argumenty bez shellu. Společný `temp.rs` poskytuje unikátní dočasné
  soubory/adresáře; archiv se vytvoří do cílové složky a instaluje se až po
  úspěchu atomicky (`hard_link` bez přepisu, `rename` s `overwrite`), chyba
  uklidí dočasná data a zachová původní archiv. Symlinky se zachovají podle
  `preserve_symlinks` (nebezpečné se odmítnou), prázdné adresáře se
  neztratí, RAR vytvořit nelze (`CreateFormat` bez Rar). Přidáno 8
  integračních testů v `crates/archive/tests/create_archives.rs` a 3 unit
  testy (chybějící/selhávající 7z bez zbytků, redakce hesla v `Debug`).
  ADR-039.
- **E5-T04** — Přidání do archivu bezpečným přebalením (103):
  **DONE** (2026-12-20). `create.rs` přidává `add_to_archive`,
  `AddOptions`, `AddReport` a `ArchiveError::EntryCollision`: podporované
  zapisovatelné formáty (TAR, TAR.GZ, ZIP, 7z) se přebalí přes dočasnou
  staging složku v cílovém adresáři, původní položky (včetně skrytých,
  prázdných adresářů a bezpečných symlinků) se zachovají, nové položky se
  sloučí (kolize je bez `replace_existing` odmítnuta, s ním bezpečně
  nahrazena), nový archiv se ověří (`detect_format` + `archive_entries`),
  obnoví se oprávnění původního archivu a teprve pak se atomicky nahradí
  `rename`. TAR.XZ a RAR jsou pro přidání odmítnuty jako read-only, chyba
  ponechá původní archiv beze změny a uklidí dočasná data. Přidáno 5
  integračních testů v `crates/archive/tests/add_archives.rs`. ADR-040.
- **E5-T05** — Test integrity a heslem chráněné archivy (105, 106):
  **DONE** (2026-12-21). Nový `crates/archive/src/integrity.rs` poskytuje
  `test_archive_integrity`, `IntegrityOptions` a `IntegrityReport`: nativní
  TAR/TAR.GZ/TAR.XZ/ZIP se čtou celé do konce (gzip/xz/ZIP CRC a AES
  autentizace), 7z/RAR se ověřují přes `7z t`/`unrar t` (program +
  argumenty bez shellu, nenulový exit je vždy `IntegrityFailed`, chybějící
  nástroj `ExternalProgramNotFound`). Přidány `ArchiveError::PasswordRequired`,
  `InvalidPassword`, `IntegrityFailed`, `archive_entries_with_password`,
  `archive_walk_with_password`, `password` v `ExtractionOptions`/`AddOptions`
  a přebalení šifrovaných archivů se stejným heslem; heslo je v `Debug`
  vždy `<redacted>`, výstup externích nástrojů se před chybou rediguje.
  Opravena přechodná ETXTBSY chyba při spouštění testovacích skriptů
  (`spawn_with_retry`). Přidány 3 integrity + 1 walk + 1 extract unit testů
  a 4 integrační testy v `crates/archive/tests/integrity_passwords.rs`.
  Dokumentace `docs/security.md`. ADR-041.
- **E5-T06** — TUI integrace archivů (090–093, 095–096, 099–103, 105–107):
  **DONE** (2026-12-21). `crates/tui/src/archive_panel.rs` (read-only
  `ArchivePanel`: prefix, adresáře, kurzor, značky, extrakční výběr) a
  `archive_worker.rs` (`ArchiveRequest`/`ArchiveOutcome`, worker + `mpsc`
  kanál, neblokující `try_recv` v event loopu). `Enter` na archiv otevře
  obsah, navigace je bezpečná, `Esc` vrací do původního panelu bez ztráty
  značek/filtru. Akce `ExtractArchive` (`Ctrl+Shift+E`), `CreateArchive`
  (`Ctrl+Shift+A`), `AddToArchive` (`Alt+Shift+A`) a `TestArchive`
  (`Alt+Shift+T`) jsou v keymapě i paletě. `general.read_only` /
  `ShellOptions::read_only` blokují zápisy archivů srozumitelným oznámením;
  čtení a integrita zůstávají povolené. Testy: 4 `archive_panel`, 4
  `archive_worker`, 4 TestBackend scénáře, 2 akceptační testy. ADR-042.
- **E5-T07** — Akceptační scénáře, fixtures, dokumentace a regrese:
  **DONE** (2026-12-21). `tests/fixtures/archives/README.md` dokumentuje
  29 deterministických fixture, formáty, výjimku `absolute.7z`, regeneraci
  a bezpečnostní scénáře; `../../escape`, absolutní cesty a escapující
  symlinky jsou testované pro všechny podporované formáty v
  `read_archives.rs` a `extract_archives.rs`. Aktualizovány
  `docs/architecture.md`, `docs/keybindings.md`, `docs/security.md`,
  `docs/decisions.md` (ADR-042), `README.md` a `config.example.toml`.

### Etapa 6 — Vzdálené systémy (DONE)

- **Uzavření (2026-12-24):** E6-T01 až E6-T08 hotové a otestované. E6-T08
  napojil `[connections] profiles`, `SystemProfileConnector`
  (`connect_profile` + `SystemKeyring`) a `PanelBackends` do TUI/aplikace,
  přidal akce/dialog připojení a přenos z akce/palety na pozadí s průběhem,
  chybou a zrušením. Tím je vyřešena výhrada auditu 2026-12-23 (chybějící
  uživatelské napojení). Volitelné live SFTP/SMB/keyring testy v tomto
  prostředí neběžely (`#[ignore]`), offline části a všechny povinné
  kontroly prošly.
- **E6-T01** — FTP a FTPS backend (108, 109): **DONE** (2026-12-21).
  `crates/fs-remote/src/ftp.rs` implementuje `FtpBackend` pro plain FTP
  a explicitní FTPS (`suppaftp` 6.3 s `rustls` a `no-log`), ověření TLS
  certifikátu přes rustls 0.23 bez možnosti vypnutí (systémové/Mozilla
  kořeny + volitelný PEM `ca_cert_file`), redigované `FtpCredentials`/
  `FtpConfig` bez `Serialize`, validaci absolutních UTF-8 cest bez `.`/`..`
  a řídicích znaků, MLSD s fallbackem na `LIST`, streamovací
  `download_to`/`upload_from`, bezpečný zápis přes dočasný soubor + `SIZE`
  + `RNFR`/`RNTO` (včetně zálohy původního cíle), rekurzivní kopii a mazání,
  poctivé `Capabilities` (`atomic_rename`/`chmod`/`chown`/`symlink`/
  `hardlink`/`resume = false`, `streaming = true`) a typované mapování chyb
  (`Connection`/`Authentication`/`Verification`/`Remote`). `FileBackend`
  rozšířeno o `read_file`/`write_file`; `LocalBackend` zapisuje přes dočasný
  soubor ve stejné složce s bezpečnou instalací. Offline testy používají
  vestavěný loopback FTP/FTPS server (`ftp/test_server.rs`, in-memory FS,
  volitelné vypnutí MLSD, simulovaná chyba `STOR`, `rcgen` certifikát);
  původně 13 FTP/FTPS testů, E6-T07 přidal 2 akceptační testy scénáře 6,
  celkem 15 FTP/FTPS (19 s 4 společnými testy `common`) + volitelné
  `#[ignore]` integrační testy v `tests/ftp_integration.rs`. Dokumentace:
  ADR-043, `docs/security.md`, `docs/architecture.md`, `README.md`.
- **E6-T02** — SFTP backend, SSH klíče a agent (110, 112, 121, 122): **DONE**
  (2026-12-22). `crates/fs-remote/src/sftp.rs` implementuje `SftpBackend`
  přes `russh` 0.63 (feature `ring`) a `russh-sftp` 4.0 na vlastním
  current-thread Tokio runtime. Ověření host key probíhá v
  `Handler::check_server_key` proti `known_hosts` (`$HOME/.ssh/known_hosts`
  nebo explicitní soubor): neznámý klíč je odmítnut s `CoreError::Verification`
  a SHA-256 fingerprintem, změněný klíč je odmítnut vždy, host certifikáty
  jsou odmítnuty. Volitelný trust-on-first-use klíč uloží a zaloguje
  fingerprint (nikdy tiše). Autentizace klíčovým souborem (RSA přes
  `HashAlg::Sha256`) i ssh-agentem (`SSH_AUTH_SOCK`); hesla ani passphrase
  se neukládají, `SftpConfig`/`Debug` rediguje uživatelské jméno. Implementace
  `FileBackend`: `list`/`stat` (včetně symlinků), `create_dir`, `create_file`
  (`CREATE|EXCLUDE|WRITE`), `read_file`, bezpečný `write_file` přes dočasný
  soubor, `rename`, streamovací rekurzivní `copy`, `move_entry` (v rámci
  složky rename, mezi složkami kopie + ověření + smazání zdroje), rekurzivní
  `remove_entry` bez následování symlinků; `create_symlink`/`create_hardlink`/
  `chmod`/`chown` vrací `Unsupported`. `Capabilities`: `atomic_rename`,
  `chmod`, `chown`, `symlink`, `hardlink`, `resume` = false, `streaming` =
  true. Společné `validate_host`/`validate_credential_value` přesunuty do
  `common.rs`. Offline testy: 26 unit testů (`sftp/tests.rs` — validace
  konfigurace, ověření host key včetně TOFU/změny/portu, mapování atributů a
  chyb) + 2 `#[ignore]` integrační testy (`tests/sftp_integration.rs` proti
  izolovanému `sshd` přes `RCOMMANDER_SFTP_*`: klíčovým souborem a přes
  ssh-agent; E6-T07 je rozdělil). ADR-044.
- **E6-T03** — SMB/Samba backend (113): **DONE** (2026-12-22).
  `crates/fs-remote/src/smb.rs` implementuje `SmbBackend` přes `smb2`
  0.44.0 (čistě Rust SMB 2/3, NTLM, podepisování, volitelné šifrování) na
  vlastním current-thread Tokio runtime; `dfs_enabled = false`,
  `auto_reconnect = false`. Jen pojmenované účty (prázdné uživatelské jméno
  odmítnuto, host/anonymní session odmítnuty jako `Authentication`,
  nepodepsané odpovědi jako `Verification`). `SmbCredentials`/`SmbConfig`
  neimplementují `Serialize` a jejich `Debug` rediguje uživatele, heslo i
  doménu. `FileBackend`: `list`/`stat` (zahazují `.`/`..`, validují názvy),
  `create_dir`, `create_file`, `read_file`, bezpečný `write_file` přes
  dočasný soubor, `rename`, streamovací rekurzivní `copy` přes ověřený
  dočasný strom, `move_entry` (v rámci složky rename, mezi složkami kopie +
  ověření + smazání zdroje), rekurzivní `remove_entry` bez následování
  odkazů; `create_symlink`/`create_hardlink`/`chmod`/`chown` vrací
  `Unsupported`. `Capabilities`: `atomic_rename`, `chmod`, `chown`,
  `symlink`, `hardlink`, `resume` = false, `streaming` = true. Offline
  testy: 37 unit testů (`smb/tests.rs` přes interní `SmbOps` seam s
  in-memory fake FS) + 1 `#[ignore]` integrační test
  (`tests/smb_integration.rs` proti izolovanému lokálnímu Samba serveru přes
  `RCOMMANDER_SMB_TEST_*`; neběžel, Samba v prostředí chybí). ADR-045.
- **E6-T04** — Uložené profily připojení a klíčenka (120, 123): **DONE**
  (2026-12-22). Schéma `[connections] profiles` a validace všech čtyř typů
  (`ftp`/`ftps`/`sftp`/`smb`) v `crates/config/src/model.rs` včetně
  rekurzivního odmítnutí citlivých klíčů s přesnou cestou a bez opakování
  hodnoty; `ConfigStore::save`/`save_config` ukládá atomicky s mode `0600`
  a při chybě ponechá původní soubor. `crates/fs-remote/src/keyring.rs`
  definuje `SecretStore` a `SystemKeyring` nad `keyring` 3.6.3
  (`async-secret-service`, `crypto-rust`, služba `rcommander`, účet = název
  profilu) bez plaintextového fallbacku; `profile.rs` poskytuje
  `resolve_profile`/`connect_profile` s redigovanými konfiguracemi a chybou
  před síťovým spojením při chybějící klíčence (SFTP klíčenku nepoužívá).
  Offline testy s fake `SecretStore`, `config` roundtrip/validace a
  `tests/keyring_integration.rs` (skutečný `SystemKeyring` v izolovaném
  podprocesu s neplatnou D-Bus adresou; skutečný roundtrip je `#[ignore]`
  za `RCOMMANDER_KEYRING_TEST=1`). ADR-046, `docs/security.md`,
  `config.example.toml`.
- **E6-T05** — Přenos mezi servery (124): **DONE** (2026-12-22).
  `crates/fs-remote/src/transfer.rs` nabízí `transfer_entry` nad
  `FileBackend` pro kopii nebo přesun souboru/adresářového stromu/symlinku
  mezi libovolnými backendy. Zápis jde přes jedinečné dočasné jméno
  v cílové složce, ověření kontroluje typ, velikost, obsah a strom včetně
  symlinků, existující cíl bez `replace` se odmítne před zápisem, potvrzená
  náhrada odloží původní cíl stranou a po ověření nainstalované cílové cesty
  jej uklidí; chyba uklidí staging a zachová zdroj i původní cíl; zdroj se
  maže až po ověřené kopii. Preflight proti `capabilities()` odmítne
  nepodporované typy před zápisem. 10 offline testů s in-memory fake backendy
  (úspěch, chyba uprostřed, kolize, poškození, náhrada, rozdílné schopnosti,
  selhání rename při instalaci s obnovou cíle, selhání smazání zdroje, přenos na sebe; E6-T06 přidal 3 testy průběhu/zrušení, celkem 13). ADR-047.
- **E6-T06** — Průběh a přenosy na pozadí (128, 129): **DONE** (2026-12-24;
  původní worker/UI doplněno produkčním napojením v E6-T08).
  `crates/fs-remote/src/transfer.rs`
  přidává `transfer_entry_with_progress`, `TransferPhase`,
  `TransferProgress` (celkový i přenesený počet souborů a bajtů) a
  kooperativní zrušení vrácením chyby z callbacku; zrušení uklidí staging
  a zachová zdroj i původní cíl. `crates/tui/src/transfer_worker.rs`
  (`TransferTask`, `TransferHandle`, `TransferUpdate`, `spawn_transfer`)
  spouští přenos v samostatném vlákně, průběh a konečný stav
  (`Completed`/`Cancelled`/`Failed`) doručuje kanálem a umožňuje `cancel()`
  (i při zahození handle). `App` spravuje `TransferDisplay` a pending
  požadavek, event loop helpery worker startují a odebírají neblokujícím
  `try_recv`; `ui.rs` zobrazuje průběh a chybový stav ve stavovém řádku.
  Testy: celkem 13 transfer testů (3 nové: průběh, zrušení během kopie,
  zrušení před instalací), 2 worker testy (pozadí a zrušení se zachováním
  cíle/zdroje a reakcí UI na vstup během blokovaného přenosu), 1 test
  event-loop helperů a 1 render test. Fronta přenosů zůstává etapě 7.
  Produkční volající `App::request_transfer` (`run_pending_copy_to_other`
  a `run_pending_move` pro různé backendy), akce `CopyToOtherPanel` /
  `CancelTransfer` a vykreslení průběhu doplnil E6-T08. ADR-048, ADR-051.
- **E6-T07** — Akceptační scénáře, dokumentace a regrese etapy 6: **DONE**
  (2026-12-23; offline část a dokumentace). Do
  `crates/fs-remote/src/ftp/tests.rs` přibyly 2 offline akceptační testy
  scénáře 6 (`scenario_6_plain_ftp_*` a `scenario_6_ftps_*`): dvě loopback
  instance, přenos oběma směry, kooperativní zrušení před instalací a
  simulované selhání `STOR`; původní cílový soubor zůstane beze změny a po
  sobě nezůstanou dočasná jména. `crates/fs-remote/tests/sftp_integration.rs`
  je rozdělený na klíčový a ssh-agentový `#[ignore]` roundtrip (oba směry,
  kolize bez `replace` zachová cíl). `docs/security.md` dokumentuje profily,
  klíčenku, ověřování certifikátů/host keys, schopnosti, společné tabulky
  volitelných síťových testů (příkazy a proměnné prostředí), matici ověření
  scénáře 6, stav prostředí a známá omezení; `docs/architecture.md` přidává
  tabulku schopností backendů, `README.md` a `tests/fixtures/README.md` jsou
  aktualizované. Žádné reálné servery ani tajné údaje v repozitáři.
  V prostředí chybí `sshd`, `smbd`/`smbclient`/`smbpasswd` a izolovaná
  Secret Service, takže live SFTP/SMB/keyring testy neběžely; FTP/FTPS
  část scénáře 6 je plně pokrytá offline loopback serverem, SFTP
  (validace/known_hosts) a SMB (fake-seam) jen offline částmi. Známá
  omezení: chybějící uživatelské napojení vzdálených připojení, profilů
  a přenosů na pozadí do TUI/aplikace (v době E6-T07; doplněno v E6-T08),
  jen explicitní FTPS, SFTP/SMB bez atomického rename/chmod/chown/symlinků/
  resume, průběh po souborech (ne bajtových blocích), fronta a resume až
  etapa 7. ADR-049, upřesněno ADR-050 a ADR-051.
- **E6-T08** — Napojení vzdálených připojení, profilů a přenosů do
  aplikace/TUI: **DONE** (2026-12-24). `crates/app/src/main.rs` předává
  načtenou konfiguraci včetně `[connections] profiles` do TUI a produkční
  `run` používá `SystemProfileConnector` (`connect_profile` +
  `SystemKeyring`). TUI drží `PanelBackends` s lokálním a připojenými
  vzdálenými backendy; `ShowConnections` (`Alt+K`, akce i paleta) otevře
  dialog profilů, připojení běží v pracovním vlákně a úspěch přepne aktivní
  panel na vzdálenou cestu `/`, chyba ponechá lokální panel s bezpečným
  oznámením. `CopyToOtherPanel` (`Alt+Shift+D`) a přesun `Move` mezi
  různými backendy spouštějí `transfer_entry_with_progress` přes
  `TransferTask`/worker s průběhem, chybou a zrušením (`CancelTransfer`,
  `Alt+Shift+X`); selhání/zrušení zachová zdroj i původní cíl. Vzdálené
  panely odmítají lokální otevření/editor/spuštění/náhled/hledání/archivy
  a operace respektují `Capabilities` (`Unsupported` s důvodem). Testy:
  8 nových TUI testů (asynchronní připojení a navigace, chyba připojení,
  omezení panelu a schopnosti, kopie z palety přes worker, zrušení,
  přesun mezi backendy včetně selhání, přenos mezi dvěma profily,
  vykreslení dialogu a označení) + 1 app test načtení profilů bez citlivých
  údajů. ADR-051.

### Etapa 7 — Fronty a synchronizace (DONE)

- **E7-T01** — Model fronty operací a stavy (184): **DONE** (2026-12-24).
  `crates/core/src/queue.rs` zavádí `OperationId`, typované
  `OperationState` (`Queued`/`Running`/`Paused`/`Completed`/`Failed`/
  `Cancelled`), `OperationRecord::transition_to` s `TransitionError`,
  `OperationOutcome`, `QueueEvent` (`StateChanged`/`Progress`/`Finished`),
  `JobContext` (`progress`/`checkpoint`/`is_cancelled`) a `OperationQueue`
  s manažerským vláknem, pracovními vlákny (omezená souběžnost), kanálem
  a kooperativní pauzou/zrušením. TUI `TransferQueue` obaluje frontu a
  zachovává kompatibilní `TransferHandle`/`spawn_transfer`; `App` drží
  `VecDeque<TransferTask>`, stavy položek v `TransferQueueItem` a aplikuje
  `QueueEvent` bez blokování; event loop používá `poll_transfer_queue_*`
  a stavový řádek zobrazuje paused/queued počty. Testy: 6 core queue testů
  (přechody/chyby, pořadí, chybový stav, cancel, pauza/resume, souběh),
  1 TUI test fronty více přenosů a responzivity UI a 1 render test
  stavového řádku. ADR-052.
- **E7-T02** — Pozastavení a pokračování přenosu (125, 126, 185, 186):
  **DONE** (2026-12-24). Keymapa, validace a ukázková konfigurace přidávají
  `PauseTransfer` (`Alt+Shift+S`) a `ResumeTransfer` (`Alt+Shift+R`);
  `App` drží požadavek a event loop jej předá `TransferQueue::{pause,resume}`
  neblokujícím způsobem. Worker volá `JobContext::checkpoint` v každém
  progress callbacku, takže pauza zastaví čtení dalších souborů a ponechá
  staging izolovaný od původního cíle; po resume stejná operace pokračuje
  od dalšího checkpointu. Chyba uprostřed přenosu staging uklidí a zachová
  zdroj i původní cíl. `ensure_resume_supported` ověří `Capabilities::resume`
  obou backendů pro obnovení přerušeného přenosu a jinak vrátí
  `CoreError::Unsupported` s názvem chybějící strany bez změny dat; vestavěné
  backendy poctivě hlásí `resume = false`. Testy: 1 nový fs-remote test
  (odmítnutí nepodporovaného resume bez změny dat), 2 nové transfer_worker
  testy (pauza/resume se zachováním cíle, chyba uprostřed), 1 nový TUI
  integrační test akcí `PauseTransfer`/`ResumeTransfer` včetně responzivity
  UI, 1 nový app test stavů a oznámení a rozšířené keymap/palette testy.
  ADR-053.
- **E7-T03** — Paralelní kopírování s omezenou souběžností (187):
  **DONE** (2026-12-25). `App::transfer_concurrency` vrací validovaný
  `transfers.concurrency` (minimálně 1) a event loop vytváří
  `TransferQueue::with_concurrency` s tímto limitem; manažerské vlákno
  `OperationQueue` nikdy nespustí více přenosů než limit. Testy pokrývají
  souběh dvou přenosů se třetím čekajícím ve frontě, izolaci chyby jednoho
  přenosu bez poškození ostatních cílů ani zdrojů, zachování původního cíle
  a úklid `.rcommander-transfer-*` dočasných dat; `config.example.toml`
  dokumentuje povolený rozsah 1–16. ADR-054.
- **E7-T04** — Ověření integrity po kopírování (188): **DONE**
  (2026-12-25). `fs-local/src/copy.rs` zavádí interní `verify_copy`:
  porovnává strukturu stromu, typy, velikosti, obsah souborů po blocích a
  cíle symlinků bez externího nástroje nebo SHA-256; neshoda nebo chyba
  čtení vrací `CoreError::Io` s přesnou cestou. Kopie souboru, symlinku i
  adresáře ověří staging před instalací a při neshodě jej uklidí a ponechá
  původní cíl; přesun mezi disky používá stejné ověření před odstraněním
  zdroje. Testy pokrývají shodnou kopii, poškození stejné velikosti,
  zkrácení, chybějící položku, změnu typu, symlink, chybu čtení a zachování
  cíle při neshodě stagingu souboru i stromu. ADR-055.
- **E7-T05** — Synchronizace adresářů (047, 189, 190): **DONE**
  (2026-12-25). `crates/search/src/compare.rs` přidává jednosměrný
  deterministický plán `SyncPlan` s typy `Copy`/`Update`/`Delete`, přesnými
  cestami, konflikty a chybami; překrývající kořeny odmítne a obousměrná
  synchronizace 191 zůstává nedostupná. `crates/tui/src/sync_dialog.rs`
  zobrazí plán a u trvalého mazání vyžádá druhé výslovné potvrzení se
  seznamem přesných cílů, `Esc` vždy zruší bez změny. `sync_worker.rs`
  plánuje i provádí na pozadí přes `FileBackend` s ověřeným stagingem, první
  chyba další akce zastaví. Akce `SynchronizeDirectories` (`Alt+Y`) je
  v keymapě, paletě a ukázkové konfiguraci, platí pro dva různé lokální
  panely a read-only ji odmítne. Testy: +17 (3 search, 4 dialog, 6 worker,
  3 app, 1 render + keymap/palette/config), celkem 948 testů. ADR-056.
- **E7-T06** — Log operací a režim pouze pro čtení (197, 198): **DONE**
  (2026-12-27). `crates/core/src/oplog.rs` zavádí typované
  `OperationKind`/`OperationStatus`/`OperationLogEntry`, omezený
  `OperationLog` a sanitizér detailů (citlivé klíče, URL userinfo,
  `Authorization`/`Basic`/`Bearer`, FTP `PASS`, soukromé klíče); záznamy
  nemají pole pro obsah souborů ani přihlašovací údaje a emitují se přes
  `tracing::info!`. `crates/core/src/readonly.rs` přináší `ReadOnlyBackend`
  delegující čtení/schopnosti a odmítající každý zápis `CoreError::ReadOnly`.
  `PanelBackends` obalí oba panely i připojené profily; `App` a event loop
  odmítají zápisové akce, dialogy i podstrčené `run_pending_*` požadavky
  včetně archivů, synchronizace a přenosů, logují `Refused` s přesnými
  cestami a stavový řádek zobrazuje `READ-ONLY · external shells unrestricted`.
  Čtení, archivní test integrity a GIO otevření zůstávají povolené; editor
  a spuštění se odmítnou. Testy: sanitizér/omezený log/emitované záznamy a
  `ReadOnlyBackend`, read-only obal backendu, průřez zápisových akcí,
  zachycení logu bez tajných údajů/obsahu, podstrčené požadavky všech typů,
  archivní worker, varování stavového řádku a acceptance scénář; celkem
  966 testů (7 ignorovaných). ADR-057.
- **E7-T07** — Akceptační scénáře, dokumentace a regrese etapy 7 (047,
  125–126, 184–190, 197–198): **DONE** (2026-12-27). `acceptance.rs` přidává
  scénář 9 (plán → dialog → první `Enter` jen otevře potvrzení trvalého
  mazání → `Cancel` nezmění data → druhé potvrzení → worker) a test
  přerušení blokovaného přenosu s čekající položkou ve frontě, responzivní
  paletou, zrušením se zachováním původního cíle a zdroje, úklidem
  dočasných dat a dokončením čekajícího přenosu. Dokumentace popisuje
  scénář 9, stavy fronty, sync plán, read-only hranice a známá omezení
  (ADR-058); celkem 968 testů (7 ignorovaných).

### Etapa 8 — Linux integrace (IN_PROGRESS)

- **E8-T01** — Vlastní akce, kontextové nabídky a asociace souborů (159–161):
  **DONE** (2026-12-27). `rcommander_config` rozšířeno o validované
  `custom_actions`, `context_menus` a `associations` včetně
  `Config::custom_action` a `Config::association_action_for_path`
  (výslovná asociace má přednost, bez ní systémové MIME `gio open`).
  `Command::Action`/`Command::CustomAction` a `CommandItem` sjednocují
  paletu a kontextovou nabídku; vlastní akce se řadí za vestavěné položky
  podle kontextu `entry`/`file`/`directory`/`panel` a výchozí ovládání
  zůstává dostupné. `App` cílí vlastní akci na aktuální položku nebo adresář
  aktivního panelu, uplatní výslovnou asociaci před archivem/GIO a odmítne
  vzdálený panel i read-only režim. `Launcher::run_custom_action` spouští
  program + `OsString` argumenty bez shellu, s `{path}` nejvýše jednou,
  bezpečně pro mezery, metaznaky a non-UTF8 bajty; chyby jsou typované
  `LaunchError`. Event loop obnoví terminál, loguje `OperationKind::CustomAction`
  (`Succeeded`/`Failed`/`Refused`) bez obsahu souborů a zobrazí oznámení.
  `config.example.toml` obsahuje prázdné výchozí sekce s příklady. Testy
  pokrývají parsování/validaci/defaulty, ukázkový config, paletu a menu
  včetně vykreslení, výběr cíle a přednost asociací, read-only/vzdálené
  odmítnutí, falešné programy s mezerami/metaznaky/non-UTF8 a logování.
  Při povinném ověření byla opravena časová podmínka `OperationQueue::cancel`
  (synchronní potvrzení manažerem před návratem, aby worker blokovaný v I/O
  po uvolnění brány necommitl cíl) a přidán regresní test v core queue;
  celkem 988 testů (7 ignorovaných). Žádná nová závislost; ADR-059.
- **E8-T02** — Integrovaný příkazový řádek, historie a doplňování
  (165–168): **DONE** (2026-12-28). Nový čistý modul
  `crates/tui/src/command_line.rs` drží řádek jako raw bajty (`Vec<u8>`),
  `parse_command` bez shellu vrací program + literární `OsString` argumenty
  a explicitní shell jen pro úvodní `!`; `CommandLine` umí editaci kurzoru,
  historii a `Tab` doplňování cest včetně mezer/metaznaků a non-UTF8 bajtů,
  `CommandHistory` je oddělená od `DirectoryHistory`. `Action::CommandLine`
  (výchozí `Alt+Shift+L`, 50 vazeb) otevírá řádek na spodním stavovém
  řádku včetně kurzoru, označení explicitního shellu a read-only varování;
  `Esc`/`Ctrl+C` zruší vstup bez spuštění (vědomá výjimka z globálního
  force-quit jen při editaci). `Launcher::run_command` spouští program +
  `OsString` argumenty bez shellu v adresáři aktivního panelu,
  `run_shell_command` jen pro `!` předá skript jako jediný argument `sh -c`.
  Event loop uvolní/obnoví terminál, loguje `OperationKind::CommandLine`/
  `Shell` (`Succeeded`/`Failed`/`Refused`), read-only i vzdálený panel
  příkaz odmítnou s oznámením. Testy pokrývají zadání, zrušení, historii,
  doplnění (non-UTF8, chybová cesta), neplatný příkaz, falešné programy,
  explicitní shell, read-only logování a vykreslení; celkem 1017 testů
  (7 ignorovaných). Žádná nová závislost; ADR-060.
- **E8-T03** je `DONE`; E8-T04 (174–176) a E8-T05 (177) jsou implementované,
  check a testy prošly, ale `BLOCKED` do ověření fmt/Clippy. E8-T06 až
  E8-T08 jsou `TODO`.

### Etapa 9 — Stabilizace (TODO)

- Nezačato. Chybí stabilizace, výkonové ověření a finální dokumentace.

## 3. Rozpracováno

- E8-T03 je `DONE` (169–171, 173). E8-T04 (174–176) a E8-T05 (177) jsou
  implementované, ale `BLOCKED`: workspace test před commitem `b53a01c`
  selhal v jednom Git status testu.
- Předchozí necommitnutá práce na `QuickPreview` v `crates/config/src/keymap.rs`
  a `crates/tui/src/app.rs` byla 2026-12-19 po schválení uživatele zazálohována
  do `/tmp/opencode/rcommander-wip-20261219/worktree.patch` (včetně kopií
  souborů) a vrácena ze stromu, protože byla syntakticky rozbitá a funkci
  neimplementovala. Do repozitáře není začleněna.

## 4. Výsledky posledních testů

- E8-T03: Ubuntu log `log-cargo.txt`; `cargo fmt`, `cargo check`, `cargo
  clippy`, `cargo test` a `cargo build --release` prošly. Testy: 1 028
  prošlých, 0 selhalo, 7 ignorovaných.
- E8-T04 + E8-T05 (2026-12-28, `log-cargo.txt`): `cargo fmt --all --
  --check`, `cargo check --workspace --all-targets`, Clippy a
  `cargo build --release` prošly. `cargo test --workspace` selhal:
  `rcommander-tui` měl 492 prošlých a 1 selhalý test
  (`git_status_worker::tests::reports_clean_and_changed_worktrees`). Log
  vznikl před commitem `b53a01c`; po něm zatím není doložený nový běh.

Prostředí: Ubuntu (toolchain verze v `log-cargo.txt` neuvedena). Datum:
2026-12-28, po dokončení E8-T03.

| Příkaz | Výsledek |
|---|---|
| `cargo fmt --all -- --check` | **Prošlo**. |
| `cargo check --workspace --all-targets` | **Prošlo bez varování**. |
| `cargo clippy --workspace --all-targets -- -D warnings` | **Prošlo bez varování**. |
| `cargo test --workspace` | **Prošlo: 1 028 testů, 0 selhalo, 7 ignorovaných**; výstup po cratech je v `log-cargo.txt`. |
| `cargo build --release` | **Prošlo bez varování**; binárka `target/release/rcommander` sestavena. |

Poznámka: `cargo fmt` a `cargo clippy` nebyly dříve dostupné; po lokální
instalaci balíčků do `~/.local` (bez rootu) byly obě kontroly spuštěny a
prošly. `SearchRequest::Search.options` je kvůli `large_enum_variant` boxované
(`Box<SearchOptions>`), sémantika API zůstala stejná. Integrační testy 7z/RAR
vyžadují nainstalované `7z`/`unrar`; pokud nástroj chybí, test daný formát
přeskočí s výpisem (offline unit testy chybějící program ověřují vždy).

## 5. Známé chyby a blokery

- **Prostředí:** `rustfmt`/`clippy`, `rg`, `fd`/`fdfind`, `7z`/`7zz` a
  `unrar`/`unrar-free` jsou nainstalované lokálně v `~/.local` (bez rootu,
  úpravy systému nebyly provedeny). `sshd`, `smbd`/`smbclient`/`smbpasswd`
  a izolovaná Secret Service stále chybí (live SFTP/SMB/keyring testy etapy
  6 proto neběžely).
- **Archive crate:** E5-T01 až E5-T05 hotové a otestované (17 unit + 5 add
  + 8 create + 14 extract + 4 integrity/password + 8 read integračních);
  TUI integrace E5-T06 a fixtures/dokumentace E5-T07 jsou hotové a testované.
- **Etapa 2 — otevřené výhrady (audit 2026-12-22):** E2-T11 nemá OSC 52,
  testy ani poctivé hlášení chyby schránky (`wl-copy`/`xclip` se spouští s
  `unwrap()` na stdin a výsledek se ignoruje; navíc se při kopírování názvu/
  cesty/marked otevře i `CopyDialog`). E2-T12 neumožňuje Undo běžného
  přejmenování/kopie: `Action::Undo` řeší jen dávku hromadného přejmenování,
  `Journal::record` se v produkčním kódu nevolá a `Journal::undo` je stub.
  Tyto funkce nejsou označené jako hotové v `TASKS.md`; jejich doplnění
  vyžaduje samostatné rozhodnutí.
- **Etapa 4:** hotové E4-T01 až E4-T08; fmt, check, clippy, testy i release
  build procházejí.
- **Etapa 5:** `DONE` — E5-T01 až E5-T07 hotové a otestované.
  Zakázaný `create_rar_archive()` a `CreateFormat::Rar` byly odstraněny
  (096 jen čtení/extrakce). V TUI zatím není dialog pro zadání hesla ani
  volbu formátu při tvorbě (tvorba používá ZIP; šifrovaný archiv při
  čtení/extraktu vrátí typovanou chybu s cestou) — jde o známé omezení,
  ne o falešně označenou hotovou funkci; úplné vynucení read-only pro
  všechny zápisy patří do etapy 7 (198).
- **Etapa 6 — DONE (2026-12-24):** E6-T01 (FTP/FTPS, 15 offline testů +
  2 `#[ignore]` integrační), E6-T02 (SFTP, 26 offline testů + 2 `#[ignore]`
  integrační pro klíč a ssh-agent), E6-T03 (SMB, 37 offline testů + 1
  `#[ignore]` integrační), E6-T04 (profily/klíčenka, fake klient + izolovaný
  test bez D-Bus + 1 skutečný roundtrip `#[ignore]`), E6-T05 (přenosy mezi
  servery, 13 offline testů s fake backendy), E6-T06 (průběh a worker,
  napojeno v E6-T08), E6-T07 (offline scénář 6, dokumentace) a E6-T08
  (profily, připojení a přenosy na pozadí v běžící aplikaci/TUI; 8 TUI
  testů + 1 app test) jsou hotové a otestované. Známá omezení: jen
  explicitní FTPS (`AUTH TLS`); SMB jen pojmenované účty bez DFS,
  auto-reconnectu a vynucení šifrování (podepisování je aktivní vždy);
  SFTP i SMB nedeklarují `atomic_rename`, `chmod`, `chown`, `symlink`,
  `hardlink`, `resume` (vrací `Unsupported`); `streaming = true` platí pro
  proudové operace backendů, ale `FileBackend::read_file`/`write_file` a
  server-to-server `transfer_entry` jsou celosouborové, takže průběh je po
  fázích a dokončených souborech, ne po bajtových blocích; fronta přenosů,
  pauza a resume patří do etapy 7. Live síťové testy (FTP/FTPS, SFTP
  klíč/agent, SMB) a skutečný keyring roundtrip vyžadují izolovaný lokální
  server/klíčenku; `sshd`, `smbd`/`smbclient`/`smbpasswd` ani izolovaná
  Secret Service v prostředí nejsou dostupné, takže tyto `#[ignore]` testy
  neběžely (FTP/FTPS část scénáře 6 je pokrytá offline loopback serverem;
  SFTP a SMB jen offline částmi). Postup a proměnné prostředí jsou
  v `docs/security.md`.
- **Etapa 7 — DONE (2026-12-27):** E7-T01 (fronta operací), E7-T02
  (pauza/resume), E7-T03 (limit souběžnosti), E7-T04 (ověření integrity),
  E7-T05 (synchronizace adresářů), E7-T06 (log operací a read-only režim)
  a E7-T07 (akceptační scénáře, dokumentace a regrese) jsou hotové
  a otestované.
- **Etapa 8 — IN_PROGRESS:** E8-T01 (`159–161`) a E8-T02 (`165–168`) jsou
  **DONE** a otestované; E8-T03 (`169–171`, `173`) je `DONE`. E8-T04
  (`174–176`) a E8-T05 (`177`) čekají na společnou kontrolu na Ubuntu;
  E8-T06 až E8-T08 jsou `TODO`.
  Funkce 178 (Git diff) a 179 (Git commit/push/pull) jsou
  zakázané a nejsou implementované. Žádný známý bloker E8-T01/E8-T02.
- **Etapa 9:** `TODO` — neimplementováno; žádné falešné `DONE`.
- **Externí nástroje v prostředí:** dostupné jsou `zip`, `unzip`, `tar`,
  `gzip`, `xz`, `gio`, `ssh`, `ssh-keygen`, `ssh-agent`, `ssh-add`, `sftp`,
  `ftp`, `lftp`, `secret-tool`, `gnome-keyring-daemon`, `dbus-run-session`
  a nově `rg`, `fd`/`fdfind`, `7z`/`7zz`, `unrar`/`unrar-free`; chybí `rar`
  (tvorba RAR je podle `SPEC.md` 096 zakázaná), `sshd` (SFTP integrační
  test), `smbclient`/`smbd`/`smbpasswd` (SMB, etapa 6) a `keepassxc-cli`
  (volitelná klíčenka).

## 6. Technická rozhodnutí

- Rozhodnutí etap 0–4: `docs/decisions.md` (ADR-001 až ADR-036).
- Etapa 4 navazuje na ADR-033 (search engine a volitelné `rg`/`fd`) a
  ADR-035 (rychlý náhled a velikosti adresářů v TUI na pozadí).
- Etapa 5: ADR-037 — přímé závislosti `flate2` a `lzma-rust2` pro nativní
  TAR.GZ/TAR.XZ (obě již byly v `Cargo.lock`), 7z/RAR jen přes ověřené
  externí `7z`/`unrar` bez shellu, magic-byte detekce, bezpečný model
  položek, limity a deterministický `archive_walk`; RAR jen čtení/extrakce.
  ADR-038 — bezpečná extrakce: validace před zápisem, dočasný soubor a
  atomické dokončení, ochrana rodičovských složek proti symlinkům, streamované
  limity a read-only odmítnutí.
  ADR-039 — tvorba archivů: nativní TAR/TAR.GZ/ZIP (AES-256), 7z přes
  `7z a` s `-snl -spd`, `-x!` a `-mhe=on`, dočasný archiv a atomická
  instalace bez přepisu, žádná tvorba RARu.
  ADR-040 — přidání do archivu bezpečným přebalením: staging v cílové
  složce, sloučení nových položek, `EntryCollision`/`replace_existing`,
  ověření nového archivu a atomická náhrada `rename`.
  ADR-041 — integrita a hesla: nativní dočtení TAR/TAR.GZ/TAR.XZ/ZIP
  (CRC/checksumy), `7z t`/`unrar t` bez shellu, typované
  `PasswordRequired`/`InvalidPassword`/`IntegrityFailed`, redakce hesla
  v chybách a `Debug`, přebalení šifrovaných archivů se stejným heslem.
  ADR-042 — TUI integrace archivů: `ArchivePanel`, `archive_worker` s `mpsc`
  kanálem, nové akce v keymapě/paletě, `general.read_only` a
  `ShellOptions::read_only` blokující zápisy archivů v etapě 5 (plné
  vynucení 198 v etapě 7).
  ADR-043 — FTP/FTPS backend: `suppaftp` 6.3 s `rustls` a `no-log`,
  explicitní FTPS s ověřením certifikátu bez možnosti vypnutí, redigované
  přihlašovací údaje bez `Serialize`, validace vzdálených cest, bezpečný
  zápis přes dočasný soubor + `SIZE` + `RNFR`/`RNTO`, poctivé schopnosti,
  typované chyby a vestavěný loopback FTP/FTPS server pro offline testy.
  ADR-044 — SFTP backend: `russh` 0.63 (`default-features = false`,
  feature `ring`) + `russh-sftp` 4.0 + vlastní Tokio runtime; ověření SSH
  host key proti `known_hosts` s povinným odmítnutím neznámého/změněného
  klíče a explicitním trust-on-first-use; klíčový soubor i ssh-agent bez
  ukládání tajných údajů; poctivé schopnosti (`atomic_rename`/`chmod`/
  `chown`/`symlink`/`hardlink`/`resume = false`, `streaming = true`);
  bezpečný zápis a kopie přes dočasný soubor, rekurzivní operace bez
  následování symlinků.
  ADR-045 — SMB backend: `smb2` 0.44.0 (čistě Rust SMB 2/3, NTLM,
  podepisování, volitelné šifrování) na vlastním Tokio runtime; jen
  pojmenované účty bez host/anonymní session, odmítnutí nepodepsaných
  odpovědí, bez DFS a auto-reconnectu; redigované přihlašovací údaje bez
  `Serialize`; poctivé schopnosti, bezpečný zápis přes dočasný soubor,
  rekurzivní kopie/přesun/mazání bez následování odkazů, typované chyby
  a offline testy přes interní `SmbOps` seam.
  ADR-046 — profily připojení a klíčenka: `[connections] profiles` bez
  tajných polí s rekurzivním odmítnutím citlivých klíčů, `SystemKeyring` nad
  `keyring` 3.6.3 (Secret Service, bez fallbacku), `resolve_profile`/
  `connect_profile` s redakcí `Debug`, atomické uložení konfigurace `0600`.
  ADR-047 — přenos mezi servery: generický `transfer_entry` nad
  `FileBackend`, staging v cílové složce, ověření typu/velikosti/obsahu/
  stromu včetně symlinků, bezpečná náhrada přes dočasnou zálohu, úklid při
  chybě a smazání zdroje až po ověření.
  ADR-048 — průběh a přenosy na pozadí: `transfer_entry_with_progress`
  s fázemi a celkovým/přeneseným objemem, kooperativní zrušení přes chybu
  callbacku s úklidem stagingu, `transfer_worker` v `rcommander-tui`
  s kanálem aktualizací, `TransferDisplay` v `App` a vykreslení ve stavovém
  řádku; fronta přenosů patří etapě 7.
  ADR-049 — akceptace etapy 6 a dokumentovaná omezení; upřesněno ADR-050.
  ADR-050 — audit etapy 6 (2026-12-23): etapa tehdy `DONE s výhradou`,
  E6-T06 částečný, E6-T08 TODO (napojení do aplikace/TUI), přesné počty
  testů a zpřesnění terminologie streamingu.
  ADR-051 — E6-T08: `SystemProfileConnector` a `PanelBackends` v TUI,
  `ShellOptions.config` z aplikace, dialog připojení na pozadí, akce
  `ShowConnections`/`CopyToOtherPanel`/`CancelTransfer`, přenosy mezi
  backendy přes transfer worker, omezení lokálních akcí na vzdálených
  panelech, kontrola `Capabilities`; etapa 6 `DONE`.
  ADR-052 — E7-T01: model fronty operací (`OperationRecord`/`OperationState`/
  `OperationQueue`/`JobContext`), kooperativní pauza a zrušení, napojení TUI
  `TransferQueue` a `App` fronty požadavků/stavů, výchozí jeden worker slot;
  `transfers.concurrency` až E7-T03.
  ADR-053 — E7-T02: uživatelské akce `PauseTransfer`/`ResumeTransfer`
  (`Alt+Shift+S`/`Alt+Shift+R`) v keymapě, paletě a konfiguraci; pauza a
  pokračování živé přenosové operace na checkpointu bez poškození cíle;
  `ensure_resume_supported` jako podmínka bezpečného obnovení přerušeného
  přenosu podle `Capabilities::resume` obou backendů (`Unsupported` bez změny
  dat u vestavěných backendů s `resume = false`).
  ADR-054 — E7-T03: napojení validovaného `transfers.concurrency` na
  `TransferQueue::with_concurrency` v event loopu, omezený souběh bez
  překročení limitu, izolace chyby jednoho přenosu a úklid dočasných dat.
  ADR-055 — E7-T04: interní `verify_copy` bez externího nástroje a SHA-256,
  ověření stagingu před instalací a sdílené ověření přesunu mezi disky.
  ADR-056 — E7-T05: jednosměrný `SyncPlan` s přesnými cestami a typy změn,
  dvoufázové potvrzení trvalého mazání, plánování a provádění na pozadí přes
  `FileBackend` s ověřeným stagingem, obousměrná synchronizace 191
  nedostupná.
  ADR-057 — E7-T06: typovaný `OperationLogEntry`/omezený `OperationLog` bez
  polí pro obsah souborů a přihlašovací údaje, sanitizér citlivých klíčů/URL/
  autorizačních hlaviček/FTP `PASS`/soukromých klíčů, `ReadOnlyBackend` a
  read-only obal panelů/profilů, guardy akcí i podstrčených požadavků včetně
  archivů, synchronizace a přenosů, povolené čtení/GIO/test integrity a
  varování stavového řádku pro externí shell.
  ADR-058 — E7-T07: akceptační scénář 9 a přerušení přenosu ve frontě.
  ADR-059 — E8-T01: validované vlastní akce (program + argumenty bez shellu,
  `{path}` nejvýše jednou), kontextové nabídky za vestavěnými položkami,
  explicitní asociace s předností před výchozím MIME/GIO, `Command`/
  `CommandItem`, `OpenKind::Custom`, `OperationKind::CustomAction`, obnova
  terminálu a read-only/vzdálené odmítnutí.
  ADR-060 — E8-T02: raw-bajtový příkazový řádek a parser bez shellu,
  explicitní `!` shell jako jediný argument `sh -c`, oddělená paměťová
  historie, path completion nad `OsString` bajty, akce `CommandLine`
  (`Alt+Shift+L`, výjimka `Ctrl+C` při editaci), `Launcher::run_command`/
  `run_shell_command`, logování `OperationKind::CommandLine`/`Shell`,
  read-only odmítnutí s varováním a obnova terminálu.
- Výchozí ovládání nepoužívá F1–F10; Enter na souboru otevírá přes GIO;
  mazání je trvalé s potvrzením; zakázané funkce se neimplementují.
- Nové závislosti jen s konkrétním důvodem, licencí a záznamem v ADR;
  pro etapu 4 byly využity stávající `regex`, `rustix`,
  `unicode-normalization` a standardní knihovna. Pro etapu 5 jsou nové
  přímé závislosti zdokumentované v ADR-037.

## 7. Další konkrétní krok

- E8-T02 je **DONE** (funkce 165–168): integrovaný příkazový řádek,
  historie a doplňování jsou implementované a otestované; povinné kontroly
  včetně release buildu prošly, dokumentace je aktualizovaná (ADR-060).
- E8-T03 je **DONE** (funkce 169–171, 173): shell/terminál, testy a
  dokumentace; povinné kontroly prošly (1 028 testů, 0 selhalo, 7
  ignorovaných; ADR-061, `log-cargo.txt`). E8-T04 + E8-T05 mají úspěšné
  fmt/check/Clippy/release; `cargo test --workspace` selhal v jednom testu.
  **Další konkrétní krok:** zopakovat povinné kontroly po commitu `b53a01c`
  a aktualizovat stavy obou úkolů podle výsledku.
