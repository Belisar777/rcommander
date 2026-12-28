# Architektura

Dokument popisuje vrstvy, závislosti a plánovaná rozhraní. Zdroj pravdy pro
rozsah funkcí je `SPEC.md`; tento dokument nevymýšlí nové funkce.

## Vrstvy a balíčky

| Crate | Odpovědnost | Etapa |
|---|---|---|
| `rcommander-core` | Doménové typy, operace, plánovač, výsledky, chyby, bezpečnostní validace | 0 (chyby), 2–3, 7 |
| `rcommander-fs-local` | Lokální soubory, metadata, odkazy, oprávnění | 2 |
| `rcommander-fs-remote` | FTP/FTPS, SFTP, SMB adaptéry | 6 |
| `rcommander-archive` | Read-only strom archivu, explicitní zápisové operace | 5 |
| `rcommander-rename` | Čistý transformační engine, preview, transakční plán | 3 |
| `rcommander-search` | Vyhledávání, filtry, duplicity, velikosti adresářů | 4 |
| `rcommander-config` | TOML, keymap, validace, reload | 1 |
| `rcommander-tui` | Ratatui/Crossterm, panely, dialogy, paleta | 1 |
| `rcommander-app` | CLI entry point a orchestrace | 0 |

## Směr závislostí

```
app ──> tui ──> config, archive, rename, search, fs-remote
 │       └──> core <── fs-local, fs-remote, archive, rename, search
 ├──> config, fs-local
 └──> core
```

Pravidla:

- `core` nezávisí na terminálu, síti ani TUI; jeho testy běží offline.
- Backendy závisí na `core`, nikdy naopak.
- `tui` nesmí blokovat při kopírování, přenosech, hledání ani výpočtu velikostí;
  dlouhé operace patří do fronty a běží mimo render smyčku.
- `app` skládá vrstvy dohromady a vlastní procesní exit kódy a logování.

## Rozhraní `FileBackend`

Read-only část je stabilizovaná v etapě 2 (`core::backend` + `fs-local`);
zápisové metody přibývají průběžně s úkoly, které je implementují, a rozšíření
pro vzdálené backends přinesla etapa 6 (`read_file`/`write_file`, typované chyby
`Connection`/`Authentication`/`Verification`/`Remote`).

- Implementované operace: `list`, `stat`, `read_file`, `write_file`,
  `create_dir`, `create_file`, `rename`, `copy`, `move_entry`, `remove_entry`,
  `create_symlink` a `create_hardlink`; `Capabilities` deklarují jen skutečně
  hotové schopnosti (lokálně atomic rename, chmod, chown, symlinky, hardlinky
  a streamování; resume až v etapě 7). `read_file`/`write_file` jsou jednotné
  celosouborové operace pro vzdálené backends; lokální backend zapisuje přes
  dočasný soubor ve stejné složce s bezpečnou instalací bez přepisu/`rename`.
- FTP/FTPS (`crates/fs-remote/src/ftp.rs`, funkce 108, 109) je první vzdálený
  backend: podporuje explicitní FTPS s ověřením certifikátu, absolutní
  UTF-8 cesty bez `.`/`..` a řídicích znaků, MLSD s fallbackem na `LIST`,
  streamovací `download_to`/`upload_from`, bezpečný zápis přes dočasný
  soubor a `RNFR`/`RNTO`, rekurzivní kopii a mazání. Schopnosti jsou poctivé
  (`atomic_rename = false`, chmod/chown/symlink/hardlink/resume = false,
  `streaming = true`); nepodporované operace vrací `Unsupported`. Podrobnosti:
  ADR-043.
- SFTP (`crates/fs-remote/src/sftp.rs`, funkce 110, 112, 121, 122) je druhý
  vzdálený backend: `russh` 0.63 + `russh-sftp` 4.0 na vlastním
  current-thread Tokio runtime, ověření SSH host key proti `known_hosts`
  (neznámý klíč odmítnut, změněný vždy, volitelný trust-on-first-use klíč
  uloží a zaloguje fingerprint), autentizace klíčovým souborem nebo
  ssh-agentem bez ukládání tajných údajů. Implementuje `list`/`stat`,
  `create_dir`, `create_file`, `read_file`, bezpečný `write_file` přes
  dočasný soubor, `rename`, streamovací rekurzivní `copy`, `move_entry`
  (v rámci složky rename, mezi složkami kopie → ověření → smazání zdroje) a
  rekurzivní `remove_entry` bez následování symlinků. Schopnosti jsou poctivé
  (`atomic_rename`, `chmod`, `chown`, `symlink`, `hardlink`, `resume` =
  false, `streaming` = true); nepodporované operace vrací `Unsupported`.
  Podrobnosti: ADR-044 a `docs/security.md`.
- SMB/Samba (`crates/fs-remote/src/smb.rs`, funkce 113) je třetí vzdálený
  backend: `smb2` 0.44 (čistě Rust, SMB 2/3, NTLM, podepisování, volitelné
  šifrování) na vlastním current-thread Tokio runtime. Používá jen
  pojmenované účty, odmítá host/anonymní session a nepodepsané odpovědi,
  nepoužívá DFS ani automatický reconnect. `SmbCredentials`/`SmbConfig`
  neimplementují `Serialize` a jejich `Debug` rediguje uživatelské jméno,
  heslo i doménu. Implementuje `list`/`stat` (zahazuje `.`/`..`, ověřuje
  názvy), `create_dir`, `create_file` (create-new), `read_file`, bezpečný
  `write_file` přes dočasný soubor, `rename`, streamovací rekurzivní `copy`
  přes ověřený dočasný strom, `move_entry` (v rámci složky rename, mezi
  složkami kopie → ověření → smazání zdroje) a rekurzivní `remove_entry`
  bez následování odkazů. Schopnosti jsou poctivé (`atomic_rename`,
  `chmod`, `chown`, `symlink`, `hardlink`, `resume` = false, `streaming` =
  true); nepodporované operace vrací `Unsupported`. Podrobnosti: ADR-045
  a `docs/security.md`.
- Uložené profily a klíčenka (`crates/config/src/{model,load}.rs` a
  `crates/fs-remote/src/{keyring,profile}.rs`, funkce 120, 123) oddělují
  necitlivé parametry připojení v TOML (`[connections] profiles`) od hesel,
  která se ukládají jen do systémové klíčenky Secret Service. Validace
  odmítá citlivé klíče a neplatná pole s přesnou cestou; `resolve_profile`
  načte heslo z klíčenky až po validaci a před síťovým spojením, SFTP
  klíčenku nepoužívá. `ConfigStore::save` zapisuje konfiguraci atomicky s
  mode `0600`. Podrobnosti: ADR-046 a `docs/security.md`.
- Přenosy mezi servery (`crates/fs-remote/src/transfer.rs`, funkce 124)
  poskytují generický `transfer_entry` nad `FileBackend` pro kopii nebo
  přesun souboru, stromu či symlinku mezi libovolnými backendy. Data se
  zapisují do jedinečného dočasného jména v cílové složce, celý výsledek se
  ověří (typ, velikost, obsah, struktura včetně symlinků) a teprve potom se
  uklidí záloha původního cíle a v režimu přesunu odstraní zdroj; selhání
  zachová zdroj i původní cíl. Schopnosti cíle se ověří preflightem před
  zápisem. Podrobnosti: ADR-047.
- Průběh a přenosy na pozadí (`crates/fs-remote/src/transfer.rs` a
  `crates/tui/src/transfer_worker.rs`, funkce 128, 129):
  `transfer_entry_with_progress` hlásí fáze a celkový/přenesený objem,
  chyba callbacku přenos kooperativně zruší a uklidí staging. TUI worker
  (`spawn_transfer`) běží v samostatném vlákně a posílá `Progress`/`Finished`
  přes kanál; `App::request_transfer` + event-loop helpery startují a
  odebírají aktualizace neblokujícím `try_recv`, `TransferDisplay` nese
  průběh i chybový stav a stavový řádek jej vykreslí. Podrobnosti: ADR-048.
- Fronta operací (`crates/core/src/queue.rs`, funkce 184):
  `OperationRecord::transition_to` validuje typované přechody
  `Queued -> Running -> Completed/Failed/Cancelled` a
  `Running <-> Paused` s `TransitionError`; `OperationQueue` má manažerské
  vlákno, až `max_concurrency` pracovních vláken a kanál událostí
  `StateChanged`/`Progress`/`Finished`. `JobContext::checkpoint` umožňuje
  kooperativní pauzu, resume a zrušení na bezpečných hranicích; chyba nebo
  panika jednoho úkolu neovlivní ostatní. TUI obaluje frontu do
  `TransferQueue` (`crates/tui/src/transfer_worker.rs`), `App` drží frontu
  požadavků a stavy položek a event loop je odesílá i odebírá neblokujícím
  `try_recv`; stavový řádek zobrazuje paused/queued počty. Počet slotů
  odpovídá validovanému `transfers.concurrency` (1–16); limit souběhu hlídá
  manažerské vlákno fronty. Podrobnosti: ADR-052 a ADR-054.
- Pozastavení a pokračování přenosu (`crates/fs-remote/src/transfer.rs`,
  `crates/tui/src/{app,lib,transfer_worker}.rs`, funkce 125, 126, 185, 186):
  akce `PauseTransfer` (`Alt+Shift+S`) a `ResumeTransfer` (`Alt+Shift+R`)
  jsou v keymapě, paletě i ukázkové konfiguraci. `App` drží požadavek na
  pauzu/resume a event loop jej předá `TransferQueue::{pause,resume}` bez
  blokování; worker volá `JobContext::checkpoint` na každém progress
  callbacku, takže pauza zastaví čtení dalších souborů a ponechá staging
  izolovaný, aniž by změnila existující cíl. Resume pokračuje ve stejné
  operaci od dalšího checkpointu; chyba nebo zrušení staging uklidí a
  zachovají zdroj i původní cíl. `ensure_resume_supported(source,
  destination)` ověří `Capabilities::resume` obou backendů pro bezpečné
  obnovení přerušeného přenosu a jinak vrátí `CoreError::Unsupported` s
  názvem chybějící strany; vestavěné backendy hlásí `resume = false`.
  Podrobnosti: ADR-053.
- Ověření integrity (`crates/fs-local/src/copy.rs`, funkce 188):
  `verify_copy` porovnává bez externích nástrojů a bez SHA-256 strukturu,
  typy, velikosti, obsah souborů po blocích a cíle symlinků; staging se
  ověří před instalací, neshoda jej uklidí a zachová původní cíl. Přesun
  mezi soubory/disky používá stejné ověření před odstraněním zdroje.
  Podrobnosti: ADR-055.
- Synchronizace adresářů (`crates/search/src/compare.rs`,
  `crates/tui/src/{sync_dialog,sync_worker,app,lib,ui}.rs`, funkce 047, 189,
  190): `plan_sync_directories` vytvoří deterministický jednosměrný plán
  s přesnými cestami a typy `Copy`/`Update`/`Delete`; konflikty (neshodné
  typy, speciální soubory), chyby čtení a překrývající se kořeny plán zneplatní.
  Obousměrná synchronizace (funkce 191) není dostupná. TUI plánuje i provádí
  na pozadí přes `FileBackend`, kopie/aktualizace používají staging a ověření
  backendu, mazání vyžaduje druhé výslovné potvrzení s výpisem přesných cílů
  a první chyba další akce zastaví. Podrobnosti: ADR-056.
- Log operací a read-only režim (`crates/core/src/{oplog,readonly}.rs`,
  `crates/tui/src/{remote,app,lib,ui,archive_worker}.rs`, funkce 197, 198):
  typované `OperationLogEntry`/`OperationLog` bez polí pro obsah souborů či
  přihlašovací údaje sanitizují citlivé klíče, URL userinfo, autorizační
  hlavičky, FTP `PASS` a soukromé klíče na `<redacted>`; záznamy se emitují
  přes `tracing::info!`. `ReadOnlyBackend` deleguje čtení a schopnosti a
  odmítá každý zápis `CoreError::ReadOnly`; `PanelBackends` jím obalí oba
  panely i připojené profily a `App` s event loopem odmítají zápisové akce
  i podstrčené požadavky včetně archivů, synchronizace a přenosů. Čtení,
  archivní test integrity a GIO otevření zůstávají povolené; stavový řádek
  varuje `READ-ONLY · external shells unrestricted`, protože externí shell
  mimo aplikaci nelze omezit. Podrobnosti: ADR-057.
- Napojení vzdálených systémů do aplikace/TUI (`crates/app/src/main.rs`,
  `crates/tui/src/{remote,lib,app,ui}.rs`, funkce 108–110, 113, 120–124,
  128, 129): aplikace předává načtenou konfiguraci včetně
  `[connections] profiles` v `ShellOptions::config`; produkční `run` používá
  `SystemProfileConnector` (`connect_profile` + `SystemKeyring`) a TUI drží
  `PanelBackends` s lokálním backendem, připojenými profily a přiřazením
  backendu k panelu. `ShowConnections` (`Alt+K`) otevře dialog uložených
  profilů, připojení běží v pracovním vlákně a úspěch přepne aktivní panel
  na vzdálenou cestu `/` (chyba ponechá lokální panel a bezpečné oznámení).
  `CopyToOtherPanel` (`Alt+Shift+D`) a přesun `Move` mezi různými backendy
  předají `TransferTask` transfer workeru; `CancelTransfer` (`Alt+Shift+X`)
  požádá o kooperativní zrušení. Vzdálené panely odmítají lokální otevření,
  editor, spuštění, náhled, hledání a archivy; zápisy kontrolují
  `Capabilities` a nepodporované operace vrací `Unsupported` s důvodem.
  `App::request_transfer` má produkční volající v event-loop helperu
  `run_pending_copy_to_other`/`run_pending_move`. Podrobnosti: ADR-051.
- Schopnosti backendů (`Capabilities`) jsou poctivé a odpovídají skutečně
  implementovaným metodám:

  | Backend | `atomic_rename` | `chmod`/`chown` | `symlink`/`hardlink` | `resume` | `streaming` |
  |---|---|---|---|---|---|
  | `LocalBackend` | ano | ano | ano | ne (jen kontroly bezpečného resume) | ano |
  | FTP / explicitní FTPS | ne | ne | ne | ne | ano |
  | SFTP | ne | ne | ne | ne | ano |
  | SMB/Samba | ne | ne | ne | ne | ano |

  `streaming = true` znamená, že backend umí streamovat obsah uvnitř svých
  operací (FTP `download_to`/`upload_from`, chunkované SFTP/SMB kopie a
  proudové čtení/zápis v `read_file`/`write_file`); `FileBackend::read_file`
  a `write_file` samy vrací/přijímají celý soubor a server-to-server
  `transfer_entry` je celosouborový, proto je průběh přenosu hlášen po
  fázích a dokončených souborech, ne po bajtových blocích.

  Nepodporované operace vrací typovanou `CoreError::Unsupported` s důvodem;
  cílové schopnosti se ověřují před zápisem (např. přenos stromu se symlinkem
  do backendu bez `symlink` se odmítne ještě před vytvořením stagingu).
- `validate_entry_name` ověřuje jediný komponent názvu nad bajty `OsStr`
  (prázdný název, `.`, `..`, `/` a NUL odmítne, non-UTF-8 propustí).
  Vytvoření používá create-new sémantiku a existující cíl nikdy nepřepíše.
- `FileEntry` drží přesný `OsString` název a `PathBuf` cestu, metadata jsou
  `Option<FileMetadata>`; chybějící hodnota se nikdy nenahrazuje nulou.
- `LocalBackend` klasifikuje podle `symlink_metadata`, takže symlink zůstává
  symlinkem, přerušený odkaz zůstává viditelný a cíl odkazu nese příznak
  „adresář“ pro navigaci.
- Zápisové operace (odkazy, práva) přidají další metody do traitu až ve
  chvíli, kdy jsou implementované a testované; UI u chybějící schopnosti
  uvede důvod, ne ji tiše obejde. `copy` zapisuje běžný soubor do dočasného
  souboru v cílové složce, adresář do dočasného stromu a symlink jako symlink;
  po dokončení je výsledek instalován atomickým přejmenováním
  (`RENAME_NOREPLACE` bez potvrzení, `rename` po potvrzení kolize). Rekurzivní
  kopie zachová strukturu, práva a časy, odmítne kopii adresáře do sebe
  (i přes symlinkový alias) a při chybě uklidí dočasná data bez dotčení
  existujícího cíle. Podrobnosti: ADR-027.
- `move_entry(source, parent, name, replace)` v `fs-local/src/move_entry.rs`
  nejprve zkusí atomický rename (`RENAME_NOREPLACE` bez potvrzení, `rename`
  po potvrzení). Při `EXDEV` (jiný souborový systém) zavolá čistou
  orchestrátorskou funkci z `core::operation`, která po úspěšné kopii ověří
  strukturu, typy, velikosti souborů a cíle symlinků celého stromu a teprve
  potom odstraní zdroj; chyba kopie ani ověření zdroj neodstraní. Kolize bez
  potvrzení a přesun adresáře do sebe (i přes symlinkový alias) se odmítnou
  před zápisem a stejná entita pod jiným jménem se nezkouší přepsat.
  Podrobnosti: ADR-028.
- `remove_entry(path, recursive)` maže trvale bez koše a bez Undo. Cesta musí
  mít běžný koncový komponent (prázdná cesta, `/`, `.` a `..` se odmítnou
  před zásahem); symlink se odstraňuje jen sám bez následování cíle, adresář
  vyžaduje výslovně `recursive = true` a maže se rekurzivně přes
  `symlink_metadata`. Chyba nese přesnou cestu. Čistá funkce
  `core::operation::remove_in_order` volá backend postupně a při první chybě
  zastaví dávku, takže žádná další položka nezmizí bez vědomí uživatele.
  Podrobnosti: ADR-029.
- `create_symlink(target, parent, name, allow_dangling)` vytvoří symlink
  s přesně uloženým cílem (relativním i absolutním) jen po validaci názvu
  a bez přepsání existující cesty; chybějící cíl vrátí `DanglingSymlink`,
  pokud volající výslovně nepovolil `allow_dangling = true`. `create_hardlink`
  odmítne adresář i neplatný název před zápisem; `EXDEV` vrátí jasnou
  `Refused` chybu s oběma cestami a existující cíl se nikdy nepřepíše.
  Podrobnosti: ADR-030.
- Vzdálený backend nemusí umět atomický rename, chmod, symlinky ani resume.
- Přesun mezi backendy = nejprve úspěšné kopírování a ověření, potom odstranění
  zdroje.
- Zápis: dočasný soubor ve stejné cílové složce, poté atomické přejmenování;
  při chybě zůstává původní cíl nedotčen. Podrobnosti: ADR-023.

## Stavy operací

Fronta operací (E7-T01) používá typované stavy:

```
Queued -> Running -> Completed
             |  \-> Failed
             |  \-> Cancelled
             \-> Paused -> Running
```

- `Paused`/`Running` jsou dosažitelné přes `OperationQueue::{pause,resume}`
  a `JobContext::checkpoint` bez blokování render smyčky; uživatelské
  ovládání pauzy/resume je napojené v E7-T02 (`Alt+Shift+S`/`Alt+Shift+R`)
  a obnovení přerušeného přenosu je podmíněné `Capabilities::resume` obou
  backendů přes `ensure_resume_supported` (jinak `Unsupported` bez změny dat).
- Neplatné přechody vrací `TransitionError` a stav records ponechají beze
  změny; terminální stav už nelze změnit.
- Undo journal existuje jen pro vratné operace; u hromadného přejmenování drží
  poslední úspěšnou dávku (`directory` + páry původní/cílový název) a provádí
  ji přes stejný dvoufázový plán (funkce 050, 071). Trvalé mazání Undo nemá a
  jiná zaznamenaná operace předchozí dávku nahradí. **Stav:** `Action::Undo`
  v TUI dnes obsluhuje jen tuto dávku hromadného přejmenování; Undo běžného
  přejmenování/kopie (funkce 050) není dokončené (viz `TASKS.md` E2-T12).
- Read-only režim (198) blokuje zápisy ve všech vrstvách: `ReadOnlyBackend`
  odmítá každý zápis včetně archivů, `App` a event loop odmítají zápisové
  akce i podstrčené požadavky (soubory, archivy, synchronizace, přenosy,
  editor/spuštění). GIO otevření zůstává dostupné a stavový řádek varuje, že
  externí shell mimo aplikaci nelze omezit. Podrobnosti: ADR-057.

## Klávesy a UI

Výchozí ovládání nepoužívá F1–F10. Závazné minimum (`SPEC.md` §5): Tab, šipky,
PageUp/PageDown, Home/End, Enter, Backspace, Space, Ctrl+P, Esc. Všechny akce
musí být dostupné z příkazové palety; MC profil je volitelný. Barvy pocházejí
z terminálu, `NO_COLOR` se respektuje.

Zkratky se parsují do `KeyChord` (`crates/config/src/keymap.rs`) a skládají se
na povinné minimum podle profilu. Profil `default` odmítá `F1`–`F10`, profil
`mc` je povoluje. Stejná zkratka pro dvě akce je konflikt s názvem obsazené
akce; nová vazba pro akci nahradí její výchozí zkratku. Aliasy terminálu
(`Ctrl+M` = `Enter`, `Ctrl+I` = `Tab`, `Ctrl+H` = `Backspace`, `Ctrl+[` = `Esc`)
jsou normalizované, viz ADR-015.

## TUI shell

- TUI zůstává bez přímého spouštění procesů: `App` pouze vystaví `OpenRequest`
  (`OpenKind::System`/`Editor`/`Run`) s přesnou cestou. Event loop požadavek
  předá `rcommander_tui::FileLauncher`, který v binárce implementuje
  `crates/app/src/launch.rs`; interaktivní editor a spuštění programu terminál
  dočasně uvolní a po návratu obnoví. Podrobnosti viz `docs/security.md`.

`rcommander-tui` je v etapě 1 závislý na `rcommander-config` (keymapa) a
`ratatui` 0.29 s crossterm backendem; v etapách 3–5 přibyly závislosti
`rcommander-core`, `rcommander-archive`, `rcommander-rename` a
`rcommander-search` (`rcommander-fs-local` je jen dev-závislost pro testy).
Vrstvy:

- `app.rs` — čistý stav (`App`): dva panely, aktivní panel, přepínač skrytých
  souborů, příznak ukončení, oznámení, režim úprav rychlého filtru a modální
  overlaye příkazové palety, konfiguračního dialogu, kontextové nabídky,
  oblíbených adresářů, informací o souboru, hledání, virtuálního panelu
  výsledků a rychlého náhledu; akce z keymapy a události myši mění stav bez
  terminálu;
- `clipboard.rs` — kopírování názvu/cesty do schránky přes `wl-copy`/`xclip`
  (bez OSC 52; částečná implementace E2-T11, viz `TASKS.md`);
- `search_dialog.rs` — čistý model 15 režimů hledání/metadat
  (`SearchDialog`), parsery velikostí a dat, validace regexů a převod na
  `SearchRequest` nebo `SavedFilter`;
- `search_worker.rs` — pracovní vlákno `spawn_search` s kanálem `mpsc`,
  převod `SearchReport`/`DirectoryComparison`/`FileComparison`/analýz na
  řádky virtuálního panelu a přesné chybové hlášky;
- `virtual_panel.rs` — čistý model `VirtualPanel` s kurzorem, scrollem,
  chybami a otevíráním umístění výsledku;
- `archive_panel.rs` — čistý read-only model `ArchivePanel` pro procházení
  validovaného stromu archivu (relativní prefix, adresáře, značky, extrakční
  výběr); původní `Panel` se při otevření archivu nemění, takže `Esc` zachová
  značky, kurzor i filtr;
- `archive_worker.rs` — `ArchiveRequest`/`ArchiveOutcome` a pracovní vlákno
  `spawn_archive_request` s kanálem `mpsc` pro extrakci, tvorbu, přidání a
  test integrity; výsledky se do event loopu doručují neblokujícím
  `try_recv` a chyby nesou přesnou cestu;
- `palette.rs` — čistý model příkazové palety (`CommandPalette`), fuzzy
  skórování a kontextové nabídky (`ContextMenu`) nad akcemi keymapy;
- `config_dialog.rs` — čistý model konfiguračního dialogu (`ConfigDialog`) nad
  pracovní kopií `Config` s validací změn přes `Config::validate()`;
- `panel.rs` — `PanelId` a view model `Panel`/`PanelEntry` s kurzorem,
  scrollem, značkami, řazením, filtrem a aktuálním adresářem; metadata jsou
  volitelná a výpis adresáře je doplní `fs-local` v etapě 2;
- `history.rs` — `DirectoryHistory` aktivního panelu (cesty `PathBuf`, zpět/vpřed,
  zkrácení dopředné historie při nové návštěvě);
- `command_line.rs` — čistý raw-bajtový model integrovaného příkazového
  řádku (`CommandLine`), oddělená `CommandHistory`, parser bez shellu
  (`parse_command` na `ParsedCommand::Program`/`Shell` pro výslovný `!`)
  a doplňování cest nad `OsString` bajty včetně non-UTF8 názvů;
- `info.rs` — čistý view model `FileInfo` pro overlay informací o souboru;
- `selection.rs` — čistý model dialogu pro masku a regex, kompilace vzoru
  a case-insensitive shoda; značky samotné drží `Panel` jako `PathBuf`;
- `create_dialog.rs` — čistý model dialogu pro nový adresář nebo prázdný
  soubor; validuje jen syntaxi názvu, existenci cíle vynucuje backend;
- `rename_dialog.rs`, `copy_dialog.rs` — čisté modely dialogů pro nový
  název přejmenování a kopie; existenci cíle a nahrazení řeší backend
  a potvrzovací `confirm_dialog.rs` s přesnou cílovou cestou; přesun
  dialog názvu nepotřebuje, jeho cílem je adresář druhého panelu;
- `delete_dialog.rs` — čistý model potvrzení trvalého mazání s počtem
  položek, seznamem přesných cest a příznakem rekurzivního mazání adresáře;
- `link_dialog.rs` — čistý model dialogu pro symbolický odkaz (cíl a název,
  přepínání polí `Tab`) a pevný odkaz (název pro přesně vybraný zdroj);
- `columns.rs` — čisté výpočty šířek sloupců, formátování velikosti a data
  a Unicode-safe ořez názvů;
- `geometry.rs` — jediná geometrie pro render i hit-test (dělení panelů,
  vnitřní oblast, mapování řádku na index položky, centrování dialogů);
- `theme.rs` — `Theme` s pojmenovanými ANSI barvami a `NO_COLOR`; `EntryKind`
  je view typ, mapování metadat patří backendu;
- `input.rs` — jediné místo překladu crossterm `KeyEvent` na `KeyChord`,
  paletové a dialogové vstupy a `MouseEvent` na `PointerEvent` (včetně pravého
  tlačítka);
- `ui.rs` — čistá render funkce (dva panely, aktivní ohraničení, seznam,
  kurzor, značky, spodní řádek);
- `lib.rs` — životní cyklus terminálu (`try_init`/`restore`, panic hook),
  zapnutí/vypnutí myši, neblokující smyčka událostí (`event::poll` 50 ms),
  správa kanálů hledání a velikostí adresářů na pozadí.

Navigace je čistě stavová: `Up`/`Down`/`PageUp`/`PageDown`/`Home`/`End` hýbou
kurzorem aktivního panelu v mezích viditelných položek, scroll drží kurzor
viditelný. `Space` označuje podle jména, takže výběr přežije změnu viditelnosti.
`Alt+H` přepíná skryté soubory v obou panelech; skrytý je název s tečkou na
začátku kromě `.` a `..`. Levé tlačítko myši aktivuje panel a vybere kliknutý
řádek, kolečko posouvá panel pod ukazatelem. Spodní řádek zobrazuje aktivní
panel, pozici, značky, řazení, filtr a nápovědu; zadávání příkazů je funkce 165
(etapa 8).

Řazení (`Alt+S`) cyklí aktivní panel mezi názvem, velikostí, datem a příponou;
adresáře jsou vždy první a chybějící metadata na konci. `columns.rs` počítá
sloupce podle `panels.columns` (`name` vždy, `size` a `date` volitelně) a při
úzkém panelu volitelné sloupce od konce zahazuje. Rychlý filtr (`Ctrl+F`) je
případově necitlivý podřetězec názvu a nemění zdrojová data; v režimu úprav
`Enter` filtr ponechá, `Esc` vymaže a ukončí, `Ctrl+C` ukončí vždy.

Každý panel má vlastní historii adresářů (`Alt+Left`/`Alt+Right`); aktuální cesta
se zobrazí ve stavovém řádku. `Alt+B` otevře seznam oblíbených adresářů
z `[favorites]`, `Enter` vybraný adresář navštíví a zapíše do historie, `Esc`
overlay zavře. `Alt+I` zobrazí informace o aktuální položce; bez vybrané položky
ukáže poctivé oznámení. Modální overlaye pohlcují ostatní akce a `Esc` zavírá
overlay místo ukončení aplikace.

`Ctrl+P` otevře příkazovou paletu se všemi akcemi keymapy a jejich živými
zkratkami; text filtruje fuzzy podsekvencí, `Enter` spustí vybranou akci
a `Esc` paletu zavře. `Alt+C` otevře modální dialog konfigurace; `Left`/
`Right`/`Space` mění vybranou volbu, `Enter` změny po validaci aplikuje na
běžící relaci a `Esc` je zahodí; `config.toml` dialog nemění. Pravé tlačítko
myši otevře kontextovou nabídku pro položku nebo panel pod ukazatelem;
nabídka se přizpůsobí okrajům terminálu a ovládá se šipkami, `Enter` a `Esc`.

Akce `ReloadConfiguration` (`Alt+Shift+U`, také v paletě) znovu načte
`config.toml` přes `ConfigStore::reload`, ověří schéma i keymap a aplikuje
je bez restartu. Při chybě nebo chybějícím souboru zůstává poslední platná
konfigurace aktivní a TUI zobrazí důvod. Reload je explicitní; soubor se
automaticky nesleduje. Externí launcher dostane novou konfiguraci po úspěšném
reloadu. Podrobnosti: ADR-014 a ADR-066.

Označování lze rozšířit maskou (`Alt+M`, `*`/`?`) a validovaným regexem
(`Alt+R`), případně inverzí viditelných položek (`Alt+V`). Vzory vybírají jen
položky viditelné podle skrytých souborů a rychlého filtru; dialog je modální
a neplatný vzor značky nezmění. Značky jsou klíčované přesnou cestou, takže
je nelze zaměnit lossy zobrazením. Podrobnosti: ADR-025.

Vytvoření adresáře (`Alt+N`) nebo prázdného souboru (`Ctrl+N`) sestaví
`CreateRequest` s přesným adresářem a `OsString` názvem. Event loop zavolá
`FileBackend::create_dir` nebo `create_file`; backend odmítne neplatný název
a soubor otevře s create-new sémantikou, takže existující cíl nikdy
nepřepíše. Chyba zůstane v otevřeném dialogu, úspěch dialog zavře, vyžádá
nový výpis a přesune kurzor na vzniklou položku přes `Panel::request_focus`.
Podrobnosti: ADR-026.

Přejmenování (`Ctrl+R`) a kopírování (`Alt+D`) otevírají modální dialog
nového názvu vedle zdroje. `RenameRequest` a `CopyRequest` nesou přesnou
cestu a `OsString` název; event loop zavolá `FileBackend::rename` nebo
`copy`. Kolize bez `replace` vrací `AlreadyExists` a otevře potvrzovací
dialog s přesnou cílovou cestou; `Esc` nebo jiné odmítnutí nezmění žádný
soubor, `Enter` zopakuje operaci s `replace = true`. Úspěch oba overlaye
zavře, vyžádá výpis panelu a zaměří výslednou položku. Podrobnosti:
ADR-027.

Přesun (`Alt+P`) přenese aktuální položku aktivního panelu do adresáře
druhého panelu pod stejným jménem. `MoveRequest` nese oba panely, přesný
zdroj, cílový adresář a `OsString` název; event loop zavolá
`FileBackend::move_entry`. Stejný nebo aliasovaný cíl, přesun adresáře do
sebe a kolize se řeší před zápisem nebo potvrzením s přesnou cílovou cestou;
`Esc` potvrzení zruší bez změny. Úspěch zavře potvrzení, vyžádá výpis obou
panelů a zaměří výslednou položku v cílovém panelu. Podrobnosti: ADR-028.

Trvalé mazání (`Delete`, funkce 030 a 032) otevře modální potvrzení
s počtem položek, jejich přesnými cestami a výslovně zvýrazněným varováním
pro rekurzivní mazání adresáře; neexistuje koš ani Undo. Označené položky mají
přednost před aktuální položkou, prázdný panel jen oznámí, že není co mazat.
`DeleteRequest` nese přesné cílové cesty a příznak rekurze; event loop zavolá
`FileBackend::remove_entry` přes `core::operation::remove_in_order`, která při
první chybě zastaví dávku. `Esc` nebo zrušení nic nesmažou, `Ctrl+C` ukončí
aplikaci bez mazání; potvrzení je vynucené vždy bez ohledu na
`general.confirm_delete`. Po úspěchu i chybě se panel obnoví, chyba ukáže
přesnou cestu a že zbývající položky nebyly smazány. Podrobnosti: ADR-029.

Symbolické (`Ctrl+L`) a pevné (`Alt+L`) odkazy otevřou modální dialog. Pro
symbolický odkaz se zadá cíl (relativní či absolutní) a nový název, přepíná se
`Tab`; pevný odkaz použije přesně vybranou položku aktivního panelu a ptá se
jen na nový název. `LinkRequest` nese druh, cíl, cílový adresář, `OsString`
název a příznak `allow_dangling`; event loop volá `create_symlink` nebo
`create_hardlink`. Existující cíl zůstane v dialogu s chybou, chybějící cíl
symbolického odkazu otevře potvrzovací dialog s přesnou cestou a odkaz vznikne
až po potvrzení; `Esc` nic nevytvoří. Úspěch dialog zavře, vyžádá výpis
a zaměří nový odkaz. Podrobnosti: ADR-030.

Chytré hromadné přejmenování (`Ctrl+Shift+R`, funkce 051–057, 059–065,
070–072) je v čistém crate `rcommander-rename`: `Rule` převádí jméno podle
zadaného pořadí, `build_plan` ověří UTF-8, platné názvy, duplicity a kolize
s existujícími položkami a sestaví plán přes unikátní dočasné názvy, takže
cyklus A ↔ B i řetěz A → B → C funguje bez přepisu. `execute_plan` volá
backend vždy s `replace == false`, při chybě obnoví již přesunuté položky
v opačném pořadí a vrátí přesný stav každé položky. `BatchRenameDialog` drží
uspořádaný seznam pravidel a živý náhled starý → nový; potvrzení vytvoří
`BatchRenameRequest`, který event loop provede a úspěch uloží do
`Journal::record_batch_rename`. `Action::Undo` (`Ctrl+Z`) načte aktuální výpis,
`build_undo_plan` ověří, že původní jména neobsadil cizí soubor (jinak Undo
odmítne s přesnou cestou a dávku v journalu ponechá), a teprve potom ji
provede. Podrobnosti: ADR-032.

Panely načítají skutečný adresář přes `FileBackend`: `Panel` si vyžádá výpis
a event loop ho předá backendu; výsledek se aplikuje jen tehdy, když cesta
stále odpovídá aktuálnímu adresáři panelu. Start načte pracovní adresář do
obou panelů, `Enter` vstoupí do adresáře nebo symlinku na adresář a u souboru
zatím zobrazí poctivé oznámení, `Backspace` přejde do nadřazeného adresáře.
Název se zobrazuje lossy, ale `PanelEntry::path` zůstává přesná cesta. Výpis
je v etapě 2 synchronní a krátký; dlouhé přenosy jdou přes frontu operací.
Podrobnosti: ADR-024.

TUI se spouští jen při terminálovém stdout; piping vypíše oznámení bez escape
sekvencí. `Esc` zavírá otevřený dialog nebo potvrzení a mimo modální režim
ukončuje aplikaci; `Ctrl+C` ukončuje vždy. Podrobnosti a důvody:
ADR-016…ADR-021.

## Konfigurace a reload

- Cesta: `${XDG_CONFIG_HOME:-$HOME/.config}/rcommander/config.toml`; relativní
  `XDG_CONFIG_HOME` se podle XDG specifikace ignoruje.
- `ConfigStore` drží cestu, aktivní konfiguraci a její původ
  (`Defaults`/`File`). Chybějící soubor při startu znamená výchozí hodnoty.
- Reload lze explicitně vyvolat z palety nebo `Alt+Shift+U`; TUI samo změny
  souboru nesleduje. `ConfigStore::reload` rozlišuje `Changed`, `Unchanged`
  a `FileMissing`. Při jakékoli chybě zůstává aktivní poslední úspěšně
  načtená konfigurace —
  překlep ani dočasná nepřítomnost souboru nesmí změnit chování; potvrzení
  trvalého mazání je vždy vynucené podle `SPEC.md` §6 a hodnota
  `general.confirm_delete = false` jej nevypíná.
- Reload mění pouze konfiguraci; obnovení obsahu panelů není jeho součástí
  (funkce 162 a 017).

## Pracovní relace

- Funkce 195–196 ukládají poslední dvojici absolutních cest panelů do
  `session.toml` vedle `config.toml`; soubor konfigurace se kvůli tomu
  nepřepisuje.
- Cesty jsou zakódované jako hexadecimální bajty, což zachová i non-UTF8
  názvy Linuxu. Soubor se zapisuje atomicky s oprávněním `0600`.
- Při startu se obnoví každá cesta, která stále odkazuje na adresář. Chybějící
  nebo neplatná cesta se nahradí aktuálním adresářem a zobrazí se oznámení;
  po normálním ukončení se uloží výsledná dvojice.

## Bezpečnostní hranice

- Mazání je trvalé, vždy s potvrzením počtu položek a cíle.
- Archivy: blokovat `../`, absolutní cesty, nebezpečné odkazy a expanzní bomby;
  limity rozbalení jsou konfigurovatelné.
- Síť: ověřovat TLS certifikáty a SSH host keys; žádná hesla v TOML ani logu.
- Log operací je typovaný, bez obsahu souborů a přihlašovacích údajů; citlivé
  hodnoty se před uložením/emisí redigují.
- Read-only režim je vynucený backendovým obalem i UI/event loopem; externí
  shell mimo aplikaci omezit nelze a UI na to varuje.
- Externí programy se spouštějí jako program + argumenty bez implicitního shellu.
- Podrobnosti o GIO, externím editoru a potvrzeném spuštění jsou v
  `docs/security.md`.

## Testovací strategie

- Unit testy jádra bez terminálu a sítě.
- Integrační testy v `crates/*/tests/` s `tempfile`; vstupní data z
  `tests/fixtures/` se nikdy nemodifikují.
- Síťové integrační testy (etapa 6) jsou oddělené od rychlých offline testů,
  `#[ignore]` a běží jen proti izolovaným lokálním službám; jejich proměnné
  prostředí a matice ověření scénáře 6 jsou v `docs/security.md`.
- Akceptační scénáře ze `SPEC.md` §7 se promítají do regresních testů etap;
  scénář 6 je offline pokrytý loopback FTP/FTPS testy, fake-seam SMB testy,
  SFTP host-key/profilovými testy a testy zrušení přenosu se zachováním cíle.
  Scénář 9 a přerušení přenosu ve frontě ověřují integrační testy v
  `crates/tui/tests/acceptance.rs`.

## Co etapa 0 neobsahuje

Binárka z etapy 0 neotevírá terminálové UI, nenačítá konfiguraci, nečte
adresáře a neprovádí žádné souborové operace. To je záměr: kostra nesmí
předstírat hotové funkce.

## Etapa 4 — vyhledávání, metadata, náhledy a velikosti

- `rcommander-search::query` nabízí `SearchQuery` s filtry `name`, `mask`
  (`*`, `?`), `content`, `regex` (`RegexTarget::Name`/`Content`, case
  insensitive), `extension`, `size` (`SizeFilter { min, max }`, včetně obou
  mezí) a `modified` (`TimeFilter { after, before }`). `SearchOptions` drží
  `root`, `recursive`, `include_hidden`, `max_results` (výchozí 10 000,
  `None` bez limitu) a `query`. Neplatný regex je `InvalidPattern`, prázdné
  nebo rozporné filtry `InvalidQuery`. Binární soubory (prvních 8192 bajtů
  obsahuje NUL) se obsahovým filtrem přeskočí a započítají do
  `skipped_binary`; shoda nese 1-based číslo řádku a ohraničený úryvek.
- Dialog hledání (`Ctrl+S`): `Up`/`Down` nebo `Left`/`Right` přepíná režim,
  `Tab` pole (u porovnání přibývá druhé pole), `Space` přepíná zaškrtávací
  volby nebo vkládá mezeru, `Backspace` maže, `Enter` validuje a spustí
  požadavek, `Ctrl+S` uloží pojmenovaný filtr, `Esc` dialog zavře. Režimy:
  `name`, `mask`, `content`, `regex`, `size`, `date`, `extension`,
  `duplicates`, `empty_directories`, `largest_files`, `disk_usage`,
  `free_space`, `space_analysis`, `compare_directories`, `compare_files`.
  Syntaxe velikosti přijímá bajty i `K`/`KiB`, `M`/`MiB`, `G`/`GiB`,
  `T`/`TiB` (desetinné `KB`/`MB`/`GB`/`TB` jsou 1000-násobky), tvary
  `>=1MiB`, `<=10KiB`, `>5`, `<5`, `7` a rozsah `1KiB..2MiB`. Datum je
  `YYYY-MM-DD` (UTC, celý den), `>=`/`<=`/`>`/`<` nebo rozsah `A..B`.
- Uložené filtry (`[search]` v TOML): povolené režimy jsou `name`, `mask`,
  `content`, `regex`, `size`, `date`, `extension`; `name` i `query` musí být
  neprázdné, bez řídicích znaků a názvy jedinečné. Stejný název existující
  filtr nahradí až po validaci celé konfigurace, takže při chybě se nic
  nezmění.
- Volitelné `[search] ripgrep`/`fd`: prázdná nebo chybějící hodnota znamená
  vypnuto. Zapnutý nástroj se spouští bez shellu jako program + argumenty;
  pokud není k dispozici, vrátí se `ToolUnavailable` s názvem programu,
  nikoli tichý fallback. Kandidáti z `rg`/`fd` se znovu ověří interním
  filtrem, takže sémantika výsledků zůstává stejná.
- Výsledky se předají do `VirtualPanel`: `Up`/`Down`, `PageUp`/`PageDown`,
  `Home`/`End` mění kurzor, `Enter` zavře panel a v aktivním panelu otevře
  adresář výsledku nebo zaměří soubor (je-li nutné, načte jeho adresář),
  `Esc` panel jen zavře. Prázdný výsledek zobrazí `No results.`, chyby
  zůstávají v panelu i ve stavovém řádku s přesnou cestou. `App` zůstává
  `Clone + PartialEq + Eq`; kanály a pracovní vlákna vlastní event loop.
- Rychlý náhled (`Alt+Q`): `preview_path` čte nejvýše výchozích 64 KiB a
  200 řádků (limity lze předat přes `PreviewOptions`), textové typy jsou
  prostý text/Markdown/JSON jako zdroj, binární/PDF/obrázky jen metadata
  (`Binary file`, bez bajtů) a adresáře metadata s počtem položek. Detekce
  kódování rozlišuje ASCII, UTF-8, UTF-8 BOM, UTF-16 LE/BE a binární data;
  nevalidní data se nikdy tiše nenahrazují. Zkrácení nese příznak
  `truncated` a zprávu `… preview truncated …`. Druhý stisk `Alt+Q` nebo
  `Esc` náhled zavře; jiná akce náhled nejprve zavře.
- Velikosti adresářů (`193`) počítá `spawn_directory_sizes` bez následování
  symlinků a vrací `DirectoryUsage`; TUI je odebírá neblokujícím `try_recv`
  v event loopu, doplní `PanelEntry.size` v obou panelech a naměřené hodnoty
  si pamatuje pro další výpisy. `disk_space` (`statvfs`) vrací celkovou,
  volnou a dostupnou kapacitu; `analyze_space` počítá celkovou velikost,
  počty, největší soubory a souhrn podle přípon. Chyby nesou přesnou cestu.
- Porovnání adresářů (`compare_directories`) je deterministické a bez
  následování symlinků, rozlišuje `OnlyLeft`/`OnlyRight`/`Different`
  (typ, velikost, obsah byte-for-byte, cíl symlinku) a respektuje
  `include_hidden`; porovnání souborů (`compare_files`) detekuje binární
  obsah a vrací řádkový výstup bez externího `diff`.

## Etapa 5 — archivy

- `rcommander-archive` je jediná vrstva, která čte a zapisuje archivy.
  Formáty: ZIP, TAR, TAR.GZ, TAR.XZ, 7z a RAR (RAR pouze čtení/extrakce;
  tvorba RARu je podle 096 zakázaná). Formát se detekuje podle magic bytes,
  přípona nerozhoduje (107). TAR.XZ a RAR nepodporují přidání a vrací
  `UnsupportedFormat`.
- Veřejné API (`crates/archive/src/lib.rs`): `detect_format`,
  `archive_entries(_with_password)`, `archive_walk(_with_password)`,
  `extract_archive`, `extract_selected_entries`, `create_archive` +
  `create_{zip,tar,tar_gz,seven_z}_archive`, `add_to_archive`,
  `test_archive_integrity`, `ArchiveLimits`, `ExtractionOptions`,
  `CreationOptions`, `AddOptions`, `IntegrityOptions` a typované
  `ArchiveError`. Všechny operace validují celý archiv před prvním zápisem;
  traversal, absolutní cesty, NUL bajty, nebezpečné symlinky, nepodporované
  typy a překročení limitů jsou odmítnuty.
- Limity (`ArchiveLimits`): `max_items`, `max_total_bytes` a
  `max_archive_size` se kontrolují před nebo průběžně bez překročení.
  Výchozí hodnoty jsou bezpečné rozumné meze; volající je může zúžit.
- Zápisy jsou atomické: extrakce streamuje přes dočasný soubor v cíli,
  tvorba a přebalení používají staging v cílové složce a výsledek instalují
  až po ověření (`hard_link` bez přepisu nebo `rename` s `overwrite`). Chyba
  uklidí dočasná data a původní cíl/archiv zůstane nedotčený. Externí `7z` a
  `unrar` se spouštějí jako program + argumenty bez shellu; chybějící nástroj
  je `ExternalProgramNotFound`. Hesla nejsou v TOML, logu ani chybách
  (redigují se) a `Debug` je zobrazuje jako `<redacted>`.
- TUI integrace (E5-T06): `Enter` na archiv otevře `ArchivePanel`; navigace
  adresáři archivu je bezpečná a `Esc` vrací do původního panelu. Akce
  `ExtractArchive`, `CreateArchive`, `AddToArchive` a `TestArchive` jsou
  výchozím keymapě i příkazové paletě a běží přes `archive_worker` na pozadí.
  Režim pouze pro čtení (`[general] read_only = true`, v TUI `ShellOptions`)
  blokuje extrakci, tvorbu a přidání srozumitelnou chybou; čtení a test
  integrity zůstávají dostupné. Úplné vynucení read-only pro všechny zápisy
  je hotové v E7-T06 (funkce 198, ADR-057).
- Fixtures a bezpečnostní scénáře jsou v `tests/fixtures/archives/`
  (README popisuje obsah, determinismus a regeneraci); testy pokrývají
  `../../escape`, absolutní cesty a escapující symlinky pro všechny formáty.

## Etapa 7 — fronty, synchronizace a read-only: akceptace a limity

- **Scénář 9 (`SPEC.md` §7):** `scenario_9_sync_reviews_plan_and_requires_explicit_delete_confirmation`
  v `crates/tui/tests/acceptance.rs` projde dva lokální adresáře přes akci
  `SynchronizeDirectories`, plánovací worker, dialog s revizí a druhý krok
  potvrzení trvalého mazání. První `Enter` jen otevře potvrzení a nic
  nezmění; `Esc`/`Cancel` ponechá oba adresáře beze změny. Po druhém potvrzení
  worker provede kopii, aktualizaci a smazání přes ověřený staging a zdroj
  zůstane nedotčený.
- **Přerušení přenosu a responzivita:** `interrupted_transfer_preserves_target_and_keeps_ui_responsive_with_queued_transfer`
  používá v testu blokovaný lokální backend s limitem souběžnosti 1. První
  přenos se zastaví ve čtení zdroje, druhý zůstane ve stavu `Queued`, UI
  mezitím otevře a zruší paletu. `CancelTransfer` zruší aktivní běžící
  operaci, původní cílový soubor i zdroj zůstanou beze změny, dočasná data
  se uklidí a čekající přenos se poté dokončí.
- **Regresní pokrytí:** `core::queue` ověřuje typované přechody, pořadí,
  chybový stav, zrušení, pauzu/resume a omezený souběh; TUI testy ověřují
  frontu přenosů, pauzu/resume na checkpointu, izolaci chyby a responzivitu
  během blokovaného I/O; `fs-local` ověřuje interní integritu kopie včetně
  poškození stejné velikosti; `search::compare` a TUI testují sync plán,
  konflikty, symlinky a dvoufázové potvrzení; `core::oplog` a TUI ověřují
  sanitizaci logu a vynucení read-only v backendu, UI i event loopu.
- **Známá omezení:** synchronizace je dostupná jen pro dva různé lokální
  panely (vzdálené panely se odmítnou) a obousměrná synchronizace 191 není
  dostupná; skutečný backendový resume vestavěné backendy nepodporují
  (`Capabilities::resume = false`, obnovení přerušeného přenosu vrátí
  `Unsupported` bez změny dat); průběh přenosu je po fázích a dokončených
  souborech, ne po bajtových blocích; read-only nelze vynutit pro externí
  shell mimo aplikaci a UI to varováním přiznává; volitelné live
  SFTP/SMB/keyring testy zůstávají `#[ignore]`, protože v prostředí chybí
  izolované služby.

## Etapa 8 — vlastní akce, kontextové nabídky, asociace a příkazový řádek

- **Konfigurace (funkce 159–161):** `Config` obsahuje `custom_actions`,
  `context_menus` a `associations`. `CustomAction` je stabilní `id`,
  popisek `label`, `program` a pole argumentů `args`; `{path}` se smí
  v argumentech vyskytnout nejvýše jednou a v programu nikdy. Validace
  odmítne prázdné/duplicitní/neplatné ID, prázdný nebo řídicí znak
  v popisku, prázdný/řídicí program, řídicí argumenty, neznámou akci
  v menu či asociaci, duplicitní vazbu akce+kontext a příponu bez
  písmen, s tečkou, oddělovačem, mezerou nebo duplicitní (bez ohledu na
  velikost písmen). `Config::custom_action(id)` vrací akci podle ID;
  `Config::association_action_for_path(path)` hledá výslovný přepis podle
  přípony bez ohledu na velikost písmen a bez záznamu vrací `None`, takže
  výchozí zůstává systémová asociace MIME (`gio open`).
- **Paleta a kontextové nabídky (funkce 159–160):** `Command` rozlišuje
  `Action` a `CustomAction(id)`; `CommandItem` nese `command`, `label`,
  `shortcut` a `display_line()`. Vlastní akce se přidají do palety
  (bez zkratky) a do kontextové nabídky pouze podle vazby na kontext:
  `entry` pro soubor i adresář, `file` pro soubor, `directory` pro
  adresář, `panel` pro prázdnou plochu panelu. Výchozí položky nabídky
  zůstávají první a jejich ovládání se nemění; v jedné nabídce se stejná
  akce neopakuje. Výběr položky v paletě či nabídce projde jednotným
  `App::execute_command`, takže vestavěné akce a vlastní akce sdílejí
  stejnou obsluhu.
- **Cíl a přednost asociací (funkce 159, 161):** vlastní akce z palety či
  menu cílí na aktuální položku aktivního panelu, případně na jeho aktuální
  adresář, pokud panel žádnou položku nemá. `Enter` na běžné položce nejprve
  ověří vzdálený panel, spustitelný soubor a adresář; poté se aplikuje
  výslovná asociace (ta má přednost před interní detekcí archivu i před
  GIO), jinak zůstává výchozí chování archivu nebo `gio open`. Explicitní
  asociace se neuplatní na adresáře a nespouští spustitelné soubory. Akce
  se neodesílá na vzdálený panel a read-only režim ji odmítne s oznámením.
- **Spouštění (funkce 159):** `Launcher::run_custom_action` ověří cestu
  (`validate_path`), najde akci podle ID, znovu validuje program a argumenty
  a spustí program + `OsString` argumenty přes `std::process::Command` bez
  shellu. `{path}` se nahradí přesnými bajty cesty jako jeden argument,
  takže mezery, metaznaky i non-UTF8 názvy zůstanou literální. Chybějící
  program, neznámá akce, neplatný program/argument, více `{path}`,
  relativní cesta i nenulový exit jsou typované `LaunchError`. Event loop
  pro `OpenKind::Custom` obnoví terminál před spuštěním a po něm (i při
  chybě), výsledek zapíše do `OperationLog` jako `OperationKind::CustomAction`
  (`Succeeded`/`Failed`/`Refused`) a zobrazí oznámení. Při ověření byla
  opravena časová podmínka `OperationQueue::cancel`: manažer aplikuje
  zrušení ještě před návratem volání, takže blokovaný worker po uvolnění
  I/O brány už necommitne cíl; `config.example.toml` dokumentuje prázdné
  výchozí sekce a příklady, žádná nová závislost nebyla přidána a funkce
  178/179 zůstávají neimplementované.
- **Příkazový řádek, historie a doplňování (funkce 165–168, E8-T02):**
  `crates/tui/src/command_line.rs` drží řádek jako raw bajty, takže
  dokončení cesty ne-UTF8 název přenese beze změny až do `OsString`
  argumentu. `parse_command` oddělí program a literální argumenty (bílé
  znaky, jednoduché/dvojité uvozovky, zpětné lomítko) bez expanze proměnných,
  globů, redirekcí nebo substitucí; `ParsedCommand::Shell` vzniká jen pro
  výslovný úvodní `!`. `CommandLine` nabízí editaci kurzoru a `Tab`
  doplňování v aktuálním lokálním adresáři (společný prefix, hlášení
  nejednoznačnosti/žádné shody, escapování mezer a metaznaků, skryté
  položky jen s tečkovým prefixem). `CommandHistory` je omezená paměťová
  historie oddělená od `DirectoryHistory` panelů.
  V `App` přibyl stav `Option<CommandLine>`, `CommandRequest` a akce
  `CommandLine` s výchozí vazbou `Alt+Shift+L` (50 výchozích vazeb,
  konfigurace `[keybindings].command_line` a položka palety). Během editace
  vlastní řádek klávesnici, `Esc`/`Ctrl+C` vstup zruší bez spuštění
  (`Ctrl+C` je vědomá výjimka z globálního force-quit jen v tomto režimu),
  šipky procházejí historii příkazů, `Tab` doplňuje a `Enter` po validaci
  zařadí požadavek do event loopu. Neplatná syntaxe ponechá řádek otevřený
  s oznámením; vzdálený panel i read-only režim příkaz odmítnou (read-only
  s varováním `READ-ONLY · external shells unrestricted` a bez historie).
  `Launcher::run_command` spustí program + `OsString` argumenty přes
  `std::process::Command` bez shellu v adresáři aktivního lokálního panelu;
  `Launcher::run_shell_command` je vyhrazen jen pro `!` a předá skript jako
  jediný argument `sh -c`. Event loop pro `run_pending_command` uvolní
  terminál před spuštěním a obnoví jej po návratu, výsledek loguje jako
  `OperationKind::CommandLine`/`Shell` (`Succeeded`/`Failed`/`Refused`)
  bez obsahu souborů a chyby zobrazí na stavovém řádku. Stavový řádek
  vykresluje `Command:`/`Shell (explicit):` s kurzorem a nápovědou.
  Testy pokrývají parser, raw-bajtovou editaci, historii, doplňování
  (včetně non-UTF8 a chyb), neplatný příkaz, neznámý program/nulový exit,
  explicitní shell, read-only/vzdálené odmítnutí, logování a vykreslení;
  bez nové závislosti, `SPEC.md` beze změny, funkce 178/179 nejsou
  implementované; bezpečnostní omezení explicitního shellu zůstává stejné.

- **Předání výběru externímu příkazu (funkce 174–176, E8-T04):** akce
  `RunCommandWithSelection` otevře příkazový řádek a připojí označené cesty
  na konec argumentů jako `OsString`; bez označení použije aktuální položku.
  Explicitní shell `!` je v této akci odmítnut, prázdný panel ohlásí důvod a
  launcher omezuje příkaz na 1 024 argumentů. Akce je v paletě a má vazbu
  `Alt+Shift+F`. Testy pokrývají přesné argumenty včetně non-UTF8 názvu,
  odmítnutí shellu/prázdného panelu, vykreslení a limit. Povinné kontroly
  fmt/check/Clippy/workspace test/release prošly (ADR-062).
- **Git status (funkce 177, E8-T05):** event loop průběžně obnovuje stav
  aktivního lokálního adresáře přes `git status --porcelain=v1` na workeru.
  Cesta jde jako samostatný argument a výsledek se aplikuje jen pokud
  adresář zůstává aktivní. Stavový řádek rozlišuje čistý, změněný, chybějící
  Git, adresář mimo repo a chybu; vzdálený panel kontrolu nemá. Testy fake
  Git skriptů ověřují stavy, worker a non-UTF8 cestu. Povinné kontroly
  fmt/check/Clippy/workspace test/release prošly; funkce 178/179 nejsou
  dostupné (ADR-063).
- **Jednorázové sudo (funkce 182–183, E8-T06):** root stav se načte při
  startu. Po lokálním `PermissionDenied` při chmod/chown TUI může nabídnout
  potvrzení jediné přesné operace; `sudo` se spouští jako program + argumenty
  po uvolnění terminálu. Read-only, vzdálené panely a proces běžící jako root
  fallback odmítnou. Jiné operace se neeskalují. Povinné kontroly
  fmt/check/Clippy/workspace test/release prošly; sudo se ověřovalo falešným
  programem a skutečná eskalace se nespouštěla (ADR-064).
- **Pracovní relace (funkce 195–196, E8-T07):** `SessionStore` ukládá
  poslední dvojici absolutních cest panelů do soukromého `session.toml`.
  Hexadecimální bajtový formát zachovává non-UTF8 názvy; při startu se
  existující adresáře obnoví a neexistující cesta se nahradí aktuálním
  adresářem s oznámením. Při normálním ukončení se uloží výsledná dvojice.
  Testy pokrývají XDG cestu, roundtrip, poškozený soubor a režim `0600`
  (ADR-065).
- **Regrese etapy 8 (E8-T08):** workspace testy pokrývají vlastní akce,
  příkazový řádek, explicitní shell, externí příkaz s výběrem, Git status,
  sudo/polkit a pracovní relace. Povinné kontroly i release build prošly.
  Volitelné síťové/keyring integrační testy zůstávají ignorované, protože
  vyžadují izolované služby; nejsou podmínkou offline workspace testu.
