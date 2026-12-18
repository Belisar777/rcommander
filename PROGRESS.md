# PROGRESS.md

## 1. Aktuální etapa a úkol

- **Etapa:** 2 — Lokální soubory (E2-T01…E2-T13 hotové; etapa 2 dokončena,
  čeká na schválení pokračování etapou 3).
- **Poslední dokončený úkol:** E2-T13 — otevření přes GIO a externí editor
  (funkce 132, 202); předtím E2-T12 — Undo poslední vratné operace (050),
  E2-T11 — kopírování názvů a cest do schránky (037–040), E2-T10 — chmod
  a chown (043, 044), E2-T09 — symbolické a pevné odkazy (041, 042).
- **Další úkol:** etapa 3 — až po výslovném schválení uživatele.
- **Stav etapy:** všechny úkoly E2-T01…E2-T13 jsou implementované a ověřené
  testy. Panely vypisují skutečný adresář, navigují `Enter`/`Backspace`,
  podporují výběr maskou/regexem/inverzí, vytváření bez přepsání,
  přejmenování, kopírování, přesun, trvalé mazání s potvrzením, symbolické
  a pevné odkazy, chmod/chown, kopírování názvů a cest do schránky, Undo
  poslední vratné operace, otevření souboru systémovou asociací přes
  `gio open`, explicitní otevření v nakonfigurovaném externím editoru
  (`Ctrl+E`) a potvrzené spuštění spustitelného souboru (`Alt+Enter`).
  Externí programy se spouštějí vždy jako program + argumenty bez shellu.
  Etapa 1 zůstává uzavřená, funkce 158 je **Neimplementovat** (ADR-022).

## 2. Dokončeno

### Etapa 0 — Kostra

| Úkol | Výstup |
|---|---|
| E0-T01 | Workspace s devíti crates odpovídajícími `SPEC.md` §4. |
| E0-T02 | `CoreError` s kontextem cesty a `source()`, alias `Result<T>`. |
| E0-T03 | Binárka `rcommander`: `--help`, `--version`, poctivé oznámení stavu, exit 2 pro neznámý argument, logování `tracing`. |
| E0-T04 | `.gitignore`, `README.md`, `config.example.toml`, `TASKS.md`, `PROGRESS.md`, `docs/architecture.md`, `docs/decisions.md`. |
| E0-T05 | Fixtures `tests/fixtures/` s dokumentací, testy izolace přes `tempfile`. |
| E0-T06 | CI workflow: fmt, check, clippy `-D warnings`, test, release build. |

### Etapa 1 — TUI + konfigurace

| Úkol | Výstup |
|---|---|
| E1-T01 | Schéma konfigurace (funkce 147, 148, 156, 157): výchozí hodnoty, strict schéma, validace, `ConfigError` s cestou pole, serializace do TOML. |
| E1-T02 | Načtení konfigurace (funkce 147, 148, 162): XDG cesta, `ConfigStore` s `ConfigSource`, chybějící soubor = defaulty, chyby s cestou, reload `Changed`/`Unchanged`/`FileMissing` se zachováním poslední dobré konfigurace; binárka hlásí diagnostiku na stderr bez pádu. |
| E1-T03 | Keymap (funkce 003, 150–154): `KeyChord` parser, aliasy `Ctrl+M/I/H/[`, profily `default`/`mc`, detekce konfliktů, přemapování akce, `Config::keymap()`. |
| E1-T04 | TUI shell (funkce 001, 002, 010, 022): dva panely s aktivním panelem, `Tab` přes keymapu, `Esc`/`Ctrl+C` ukončení, `Theme` s pojmenovanými ANSI barvami a `NO_COLOR`, zvýraznění typů souborů, bezpečný životní cyklus terminálu (`try_init`/`restore`, panic hook), start jen při terminálovém stdout, poctivé placeholdery bez falešných dat. |
| E1-T05 | Navigace a práce s panelem (funkce 002, 004, 005, 006): pohyb kurzoru se scrollem, značky podle jména, přepínač skrytých souborů `Alt+H`, levá myš a kolečko, spodní stavový/ příkazový řádek, společná geometrie pro render i hit-test. Zadávání příkazů zůstává na funkci 165 (etapa 8). |
| E1-T06 | Řazení, vlastní sloupce, rychlé filtrování (funkce 007, 008, 009): `Alt+S` cyklí řazení aktivního panelu (název/velikost/datum/přípona, adresáře první, stabilní pořadí, chybějící metadata na konci), `panels.columns` s validací a sloupci `name`/`size`/`date`, ořezání volitelných sloupců na úzkém panelu, formátování velikosti a UTC data, `Ctrl+F` režim rychlého filtru s `Enter`/`Esc`/`Ctrl+C`, indikátory ve stavovém řádku a placeholder bez shod. |
| E1-T07 | Historie, oblíbené adresáře, informace o souboru (funkce 012, 013, 016): `DirectoryHistory` s `PathBuf` v každém panelu, `Alt+Left`/`Alt+Right` zpět/vpřed s oznámením bez historie, `[favorites]` v konfiguraci s validací absolutních cest, modální overlay oblíbených `Alt+B` s navigací a `Enter` pro přepnutí aktivního panelu, modální overlay informací o souboru `Alt+I` s metadaty a `Esc` zavřením, zobrazení aktuální cesty ve stavovém řádku. |
| E1-T08 | Příkazová paleta a kontextová nabídka (funkce 003, 020): model `CommandPalette`/`ContextMenu` nad akcemi keymapy s živými zkratkami, fuzzy případově necitlivá podsekvence s preferencí souvislých shod a začátků slov, `Ctrl+P` modální paleta s dotazem a navigací (`Enter` spustí akci, `Esc` zavře), pravé tlačítko myši otevře kontextovou nabídku položky/panelu ukotvenou u ukazatele a přizpůsobenou okrajům terminálu, ovládání `Up`/`Down`/`Home`/`End`/`Enter`/`Esc`, levý klik zavírá, modální overlaye pohlcují myš. |
| E1-T09 | TUI dialog konfigurace (funkce 164): `ConfigDialog` nad pracovní kopií `Config` nabízí skryté soubory, potvrzení mazání, řazení, sloupce `size`/`date` a profil kláves, každou změnu validuje přes `Config::validate()` a při chybě zachová předchozí hodnotu; výchozí vazba `Alt+C` otevírá modální dialog s `Up`/`Down`/`Home`/`End`, `Left`/`Right`/`Space`, `Enter` aplikací na běžící relaci (skryté soubory, řazení obou panelů, sloupce, oblíbené, keymapa) a `Esc` zrušením; `config.toml` se nikdy nemění a overlay pohlcuje akce i myš. |

### Etapa 2 — Lokální soubory

| Úkol | Výstup |
|---|---|
| E2-T01 | Read-only backend (průřezové funkce pro 007, 008, 016 a základ 023–044, 049): `FileBackend` s `capabilities`, `list` a `stat`, `FileEntry` s přesným `OsString` názvem, `PathBuf` cestou a volitelnými metadaty, `LocalBackend` bez následování finálního symlinku, s viditelným přerušeným odkazem, příznakem „cíl je adresář“ a chybami s cestou. |
| E2-T02 | Výpis adresáře v panelech (funkce 001, 002, 006, 012, 013 s reálnými daty; průřezově 007, 008, 016): `Panel` drží požadavek na výpis, event loop ho načte přes `FileBackend` a aplikuje jen když cesta stále odpovídá aktuálnímu adresáři; start v pracovním adresáři, `Enter` do adresáře/symlinku na adresář, `Backspace` do nadřazeného, chybová oznámení, mapování metadat a archivů, přesná cesta i pro non-UTF-8 názvy. |
| E2-T03 | Výběr podle masky, regexu a inverze (funkce 033–036): značky klíčované `PathBuf`, maska `*`/`?` case-insensitive, validovaný case-insensitive regex přes crate `regex`, výběr jen viditelných položek podle skrytých souborů a filtru, inverze viditelných se zachováním ostatních značek, modální dialog `Alt+M`/`Alt+R` a akce `Alt+V`, konfigurovatelné vazby. |
| E2-T04 | Vytvoření adresáře a prázdného souboru (funkce 026, 027): `validate_entry_name` v core nad bajty `OsStr`, `FileBackend::{create_dir,create_file}` s `create_dir`/`OpenOptions::create_new`, `LocalBackend` bez přepsání existujícího cíle, modální dialog `Ctrl+N`/`Alt+N`, `CreateRequest` zpracovaný event loopem, chyba zůstává v dialogu, úspěch obnoví panel a přesune kurzor na novou položku. |
| E2-T05 | Přejmenování s kontrolou kolizí (funkce 025, 049): `FileBackend::rename` s `renameat2(RENAME_NOREPLACE)` bez potvrzení a `rename` po potvrzení, `RenameDialog`/`RenameRequest` vedené event loopem, potvrzovací dialog s přesnou cílovou cestou, odmítnutí nic nezmění a úspěch obnoví panel s fokusem na výsledek; výchozí vazba `Ctrl+R`. |
| E2-T06 | Kopírování souborů a adresářů (funkce 023, 041, 049): `FileBackend::copy` a `LocalBackend::copy` zapisují soubor do dočasného souboru v cílové složce, adresář rekurzivně do dočasného stromu a symlink jako symlink; zachovávají práva a časy, odmítají kopii adresáře do sebe (i přes symlink), při chybě uklidí dočasná data a nechají cíl nedotčen; kolize vyžaduje potvrzení, jinak `RENAME_NOREPLACE`; `CopyDialog`/`CopyRequest`, potvrzovací overlay, vykreslení, výchozí vazba `Alt+D`. |
| E2-T07 | Přesun souborů a adresářů (funkce 024, 049): `FileBackend::move_entry` a `LocalBackend` používají v rámci jednoho systému `renameat2(RENAME_NOREPLACE)`/`rename`, při `EXDEV` čistou orchestratorku `core::operation::move_with_copy_fallback`, bezpečnou kopii, rekurzivní ověření stromu (jména, typy, velikosti, symlinky) a teprve potom odstranění zdroje bez následování symlinků; kolize, stejná entita pod jiným jménem a přesun adresáře do sebe (i přes symlinkový alias) se odmítnou před zápisem; `MoveRequest`/`MoveConfirmation` přesouvají položku aktivního panelu do druhého panelu, potvrzovací overlay ukáže přesnou cílovou cestu, úspěch obnoví oba panely s fokusem cíle, výchozí vazba `Alt+P`. |
| E2-T08 | Trvalé mazání s potvrzením (funkce 030, 032): `FileBackend::remove_entry` a `LocalBackend` odmítnou kořen/`.`/`..`/prázdnou cestu před zásahem, symlink odstraní jen sám, adresář jen s výslovně potvrzenou rekurzí bez následování symlinků a chybu vrátí s přesnou cestou; `core::operation::remove_in_order` maže v pořadí a při první chybě zastaví dávku; `DeleteDialog` vypíše počet a přesné cíle, zvýrazní rekurzivní mazání a nabízí jen trvalé potvrzení bez koše a Undo; `Action::Delete` (`Delete`, konfigurovatelné) s předností označených položek, prázdným výběrem bez akce, obnovením panelu a hlášením přesné chyby; potvrzení vynucené i při `general.confirm_delete = false`. |
| E2-T09 | Symbolické a pevné odkazy (funkce 041, 042): `FileBackend` a `LocalBackend` přidaly `create_symlink` (relativní i absolutní cíl beze změny, create-new bez přepsání včetně přerušeného odkazu, typovaná chyba `DanglingSymlink` bez povolení) a `create_hardlink` (stejný inode, odmítnutí adresáře před zápisem, `EXDEV` jako jasná chyba s oběma cestami); `LinkDialog`/`LinkRequest`/`LinkConfirmation` vedené event loopem, dialog cíle a názvu s `Tab`, potvrzení přerušeného odkazu až po výslovném `Enter`, chyby s přesnou cestou v dialogu, úspěch s refreshem a fokusem; akce `Symlink` (`Ctrl+L`) a `Hardlink` (`Alt+L`) konfigurovatelné a v paletě. |
| E2-T10 | chmod a chown (funkce 043, 044): `FileBackend::{chmod,chown}` a `LocalBackend` s validací osmičkového režimu 0–7777 a číselného uid/gid, chybou oprávnění s přesnou cestou a změnou cíle symlinku; `PermissionDialog` s polem režimu/vlastníka, `Action::Chmod`/`Chown` (výchozí `Alt+X`/`Alt+O`), potvrzení změny a obnovení panelu. |
| E2-T11 | Kopírování názvů a cest do schránky (funkce 037–040): `crates/tui/src/clipboard.rs` s `wl-copy`/`xclip`, lossy přenos přesných `OsString`/`PathBuf`, seřazený výběr označených oddělený novým řádkem a poctivé oznámení při prázdném výběru či chybě nástroje; akce `CopyName`/`CopyPath`/`CopyMarked` s výchozími `Alt+Shift+C`/`Alt+Shift+P`/`Alt+Shift+M`. |
| E2-T12 | Undo poslední vratné operace (funkce 050): `crates/core/src/journal.rs` s `Journal`, `UndoType` (`Rename`/`Copy`) a `JournalEntry`; journal drží jen poslední vratnou operaci, `undo()` ji odebere a vrací ji jednou, mazání Undo nemá; `App` zaznamenává potvrzené přejmenování a kopii. |
| E2-T13 | Otevření přes GIO a externí editor (funkce 132, 202): `crates/app/src/launch.rs` spouští `gio open -- <cesta>` a nakonfigurovaný editor jako program + argumenty bez shellu; `{path}` se nahradí přesně jednou nad bajty `OsStr` (non-UTF-8 cesta zůstane přesná); spustitelný soubor se Enterem nespustí (GIO ho odmítne), `Action::Edit` (`Ctrl+E`) otevře editor, `Action::Run` (`Alt+Enter`) vyžádá potvrzení a spustí jen pravidelný soubor s execute bitem; chyby (nenulový exit, chybějící program, nebezpečná cesta) se zobrazí jako oznámení; terminál se u interaktivních programů dočasně uvolní a obnoví; konfigurace keymapy nově aplikuje i `copy_*`, `chmod`, `chown`, `edit`, `run` a explicitní vazby mají přednost před volitelnými výchozími (mandatorní minimum zůstává chráněné). |


Etapa 0: commity `cecb683`, `8d98fe9`. Etapa 1: E1-T01 `5ef511f`,
E1-T02 `4cb51be`, E1-T03 `c87ddd8`, E1-T04 `6aa2872`,
E1-T05 `d00f801`, E1-T06 `5c677bc`, E1-T07 `18816c9`,
E1-T08 `3254cfb`, E1-T09 `4f6d9e9`. Etapa 2: E2-T01 `4f9d391`,
E2-T02 `290bfdf`, E2-T03 `ddc2594`, E2-T04 `6fe22e2`, E2-T05 `964a611`,
E2-T06 `2344e2a` (spolu s TUI napojením E2-T05), E2-T07 `da425c0`,
E2-T08 `ccece87`, E2-T09 `10acc5e`, E2-T10 `924eabf`, E2-T11 `123a0ef`, E2-T12 `9de391e`, E2-T13 `3b45ae6`.

## 3. Rozpracováno

Žádný úkol není rozpracovaný. E2-T13 je dokončený a ověřený; etapa 2 je uzavřená a čeká na schválení další etapy.

## 4. Výsledky posledních testů

Prostředí: Ubuntu 26.04, `rustc 1.93.1`, `cargo 1.93.1`. Systém nemá
nainstalovaný `rustfmt` ani `clippy`; oba nástroje byly rozbaleny z balíčků
`rustfmt-1.93` a `rust-1.93-clippy` do
`/tmp/opencode/rust-tools/usr/lib/rust-1.93/bin` (`rustfmt 1.8.0`,
`clippy 0.1.93`) a přidány do `PATH`. CI používá standardní toolchain
s komponentami `rustfmt` a `clippy`.

| Příkaz | Výsledek |
|---|---|
| `cargo fmt --all -- --check` | OK |
| `cargo check --workspace --all-targets` | OK |
| `cargo clippy --workspace --all-targets -- -D warnings` | OK, 0 varování |
| `cargo test --workspace` | OK, **564 testů** prošlo, 0 selhalo |
| `cargo build --release` | OK, `target/release/rcommander` |

Nové testy E2-T10–E2-T13:

- `crates/app/src/launch.rs`: falešné `gio` a editor skripty v izolovaných
  dočasných adresářích — předané argumenty, cesta s mezerami a metaznaky
  bez shellu, nenulový exit, chybějící program bez paniky, přesně jedno
  `{path}` (nula i dva výskyty odmítnuty), non-UTF-8 cesta, odmítnutí
  spustitelného souboru pro GIO, relativní/NUL/prázdné cesty bez spuštění,
  potvrzené spuštění spustitelného souboru, odmítnutí ne-spustitelného
  souboru a nenulový exit;
- `crates/tui/src/app.rs`: Enter na běžném souboru vytvoří `OpenRequest`
  `System`, Enter na spustitelném souboru nic nespustí a zobrazí oznámení,
  `Action::Edit` vytvoří požadavek na editor, `Action::Run` vyžádá potvrzení
  s přesnou cestou, potvrzení vytvoří požadavek `Run`, zrušení nic nespustí;
- `crates/config`: výchozí vazby `Ctrl+E`/`Alt+Enter`, override výchozích
  vazeb explicitní hodnotou (včetně původně kolizního `cycle_sort` vs
  `chown`), ochrana mandatorních kláves, aplikace `copy_*`, `chmod`, `chown`,
  `edit`, `run` a aktualizované `config.example.toml`.

Nové testy E2-T09:

- `crates/core/src/error.rs`: chyba `DanglingSymlink` nese přesný cíl
  a srozumitelnou zprávu;
- `crates/fs-local/src/backend.rs`: relativní i absolutní symbolický odkaz,
  existující cíl včetně přerušeného odkazu bez přepsání, přerušený cíl
  s `allow_dangling` `false`/`true`, neplatné názvy a prázdný cíl bez zápisu,
  chyba oprávnění s přesnou cestou (s přeskočením při `CAP_DAC_OVERRIDE`),
  pevný odkaz se stejným inode a `nlink`, odmítnutí adresáře před zápisem,
  existující cíl bez přepsání, chybějící zdroj a neplatné názvy, přechod
  mezi `/tmp` a `/dev/shm` s jasnou chybou (s přeskočením bez samostatného
  systému), chyba oprávnění, non-UTF-8 názvy obou typů;
- `crates/tui/src/link_dialog.rs`: přepínání polí `Tab`, validace prázdného
  cíle a neplatného názvu, přesný zdroj pevného odkazu, názvy a popisy;
- `crates/tui/src/input.rs`: mapování `LinkInput` včetně `Tab`/`BackTab`
  a ignorování zkratek;
- `crates/tui/src/app.rs`: požadavek obou typů, chybějící vybraná položka,
  existující cíl s přesnou cestou, potvrzení přerušeného odkazu, jeho
  zrušení i potvrzení, úspěch s refreshem a fokusem, modalita vůči akcím
  a myši;
- `crates/tui/src/ui.rs`: vykreslení obou polí a nápovědy, zdroje pevného
  odkazu a validační chyby, potvrzení přerušeného odkazu s přesnými cestami;
- `crates/tui/src/lib.rs`: průchod přes `LocalBackend` pro relativní
  a absolutní symbolický odkaz, existující cíl, potvrzení a zrušení
  přerušeného odkazu, pevný odkaz včetně odmítnutí adresáře, chyba oprávnění
  s přesnou cestou (s přeskočením při `CAP_DAC_OVERRIDE`) a zrušení bez
  vytvoření;
- `crates/config`: akce `Symlink`/`Hardlink`, výchozí vazby `Ctrl+L`/`Alt+L`,
  konflikty hlášené s poli `keybindings.symlink`/`keybindings.hardlink`,
  počet 31 vazeb a klíče v `config.example.toml`.

Nové testy E2-T08:

- `crates/core/src/operation.rs`: pořadí mazání a počet smazaných, zastavení
  při první chybě bez dotčení dalších položek, prázdný seznam;
- `crates/fs-local/src/backend.rs`: smazání souboru, neprázdného adresáře
  jen s výslovnou rekurzí, symlinků bez následování cíle (shora i uvnitř
  stromu), odmítnutí `/`, `.`, `..`, prázdné a nadřazené cesty, chybějící
  cíl s přesnou cestou, chyba oprávnění s přesnou cestou (s přeskočením při
  `CAP_DAC_OVERRIDE`) a non-UTF-8 název;
- `crates/tui/src/delete_dialog.rs`: počet, přesné cíle, příznak rekurze,
  titulek pro jednu i více položek;
- `crates/tui/src/app.rs`: potvrzení pro aktuální soubor i adresář, přednost
  označených položek seřazených podle cesty, prázdný panel bez požadavku,
  zrušení bez změny, úspěch s cestou i počtem a refreshem panelu, chyba
  s přesnou cestou a hláškou o nesmazaných zbývajících položkách, vynucené
  potvrzení i při `confirm_delete = false`, modalita vůči akcím i myši;
- `crates/tui/src/ui.rs`: vykreslení počtu, přesného cíle, varování o absenci
  koše a Undo, zvýrazněné rekurzivní varování a oznámení po zrušení;
- `crates/tui/src/theme.rs`: `danger_style` tučně červeně a tučně bez barev;
- `crates/tui/src/lib.rs`: mazání souboru a neprázdného adresáře se symlinkem
  přes `LocalBackend`, označené položky včetně non-UTF-8, `Esc` a `Ctrl+C`
  bez mazání, zastavení dávky při chybě oprávnění s přesnou cestou
  a nedotčenými pozdějšími položkami, prázdný panel;
- `crates/config`: akce `Delete`, výchozí vazba `Delete`, konflikt hlášený
  s polem `keybindings.delete`, počet vazeb 29 a klíč `delete`
  v `config.example.toml`.

Nové testy E2-T07:

- `crates/core/src/operation.rs`: pořadí `rename`/`copy`/`verify`/`remove`
  u úspěchu i `EXDEV`, chyba `rename` nezahájí kopii, chyba `copy` ani
  `verify` neodstraní zdroj, chyba odstranění po ověřené kopii se ohlásí;
- `crates/fs-local/src/backend.rs`: přesun souboru i rekurzivního adresáře
  v jednom systému, kolize bez přepsání i potvrzené nahrazení, zákaz přesunu
  adresáře do sebe včetně vnořeného adresáře a symlinkového aliasu, zákaz
  přesunu na stejnou entitu přes hardlink i s `replace`, neplatné názvy
  a chybějící zdroj, non-UTF-8 název, přesun mezi `/tmp` a `/dev/shm`
  (soubor s právy, strom se symlinkem, kolize s potvrzením, chyba kopie
  speciálního souboru se zachováním zdroje a úklidem dočasných dat);
- `crates/tui/src/app.rs`: požadavek na položku levého i pravého panelu,
  prázdný panel a chybějící cíl, stejná cesta, adresář do sebe, kolize
  s potvrzením a odmítnutím bez změny, potvrzené nahrazení s refreshem obou
  panelů a fokusem cíle, chyba oprávnění, odmítnutí backendem a modalita
  potvrzení vůči akcím i myši;
- `crates/tui/src/ui.rs`: vykreslení potvrzení přesunu s přesným zdrojem
  a cílem a oznámení po zrušení;
- `crates/tui/src/lib.rs`: přesun přes `LocalBackend` mezi panely s refreshem
  obou panelů, kolize a potvrzení, odmítnutí bez změny, přesun z pravého
  panelu a zákaz přesunu adresáře do sebe přes symlinkový alias;
- `crates/config`: akce `Move`, výchozí vazba `Alt+P`, konflikt hlášený
  s polem `keybindings.move`, počet vazeb 28 a klíč `move`
  v `config.example.toml`.

Nové testy E2-T05:

- `crates/fs-local/src/backend.rs`: přejmenování souboru i adresáře
  s obsahem, kolize bez nahrazení se zachováním zdroje i cíle, potvrzené
  nahrazení, přejmenování na stejný název jako no-op, neplatné názvy
  a chybějící zdroj, chybějící právo zápisu s cestou zdroje;
- `crates/tui/src/rename_dialog.rs`: validace názvu, editace vstupu
  a mazání chyby;
- `crates/tui/src/app.rs`: požadavek pro vybranou položku, neplatný název
  bez požadavku, kolize s potvrzením přesné cesty, odmítnutí bez změny,
  potvrzené nahrazení s fokusem výsledku, chyba oprávnění;
- `crates/tui/src/ui.rs`: vykreslení dialogu zdroje, vstupu, nápovědy
  a validační chyby;
- `crates/tui/src/lib.rs`: přejmenování přes `LocalBackend` v event loopu
  s obnovením panelu;
- `crates/config`: výchozí vazba `Ctrl+R`.

Nové testy E2-T06:

- `crates/fs-local/src/backend.rs`: kopie souboru s právy a časy, kolize bez
  přepsání, potvrzené přepsání, rekurzivní kopie adresáře se strukturou,
  právy, časy a symlinkem, kopie symlinku včetně přerušeného, zákaz kopie
  adresáře do sebe a vnořeného podadresáře, chybějící zdroj, neplatné názvy,
  chyba během rekurzivní kopie i při kopii souboru s úklidem dočasných dat,
  nahrazení adresáře bez sloučení, non-UTF-8 názvy;
- `crates/tui/src/copy_dialog.rs`: validace názvu, editace vstupu a mazání
  chyby;
- `crates/tui/src/app.rs`: požadavek na aktivním pravém panelu, neplatný
  název, kolize a odmítnutí bez změny, potvrzené přepsání s fokusem,
  chyba oprávnění, modalita dialogu i potvrzení vůči akcím a myši;
- `crates/tui/src/ui.rs`: vykreslení copy dialogu a potvrzovacího overlay
  s přesnou cílovou cestou a chybou po zrušení;
- `crates/tui/src/lib.rs`: kopie přes `LocalBackend` včetně kolize,
  potvrzení a odmítnutí s nezměněným cílem;
- `crates/config`: vazba `Alt+D` v keymapě, modelu a `config.example.toml`.

Nové testy E2-T01:

- `crates/core/src/backend.rs`: spustitelnost jen u běžného souboru s execute
  bitem, lossy zobrazení při zachování přesné cesty, výchozí `Capabilities`
  všechny `false`;
- `crates/fs-local/src/backend.rs`: prázdný adresář bez `.`/`..`, skryté
  a spustitelné soubory, adresář s příznakem navigace, symlink na adresář,
  přerušený symlink, non-UTF-8 název, `stat` symlinku se surovým cílem,
  chybějící cesta, soubor místo adresáře, adresář bez oprávnění (s korektním
  přeskočením při běhu s `CAP_DAC_OVERRIDE`).

Nové testy E2-T04:

- `crates/core/src/backend.rs`: platné názvy včetně diakritiky a non-UTF-8,
  odmítnutí prázdného názvu, `.`, `..`, `/` a NUL;
- `crates/fs-local/src/backend.rs`: vytvoření adresáře a prázdného souboru
  s návratovou cestou, existující cíl bez přepsání obsahu pro soubor
  i adresář, neplatné názvy bez jakéhokoli zápisu, chybějící právo zápisu
  s cestou cíle (s přeskočením při `CAP_DAC_OVERRIDE`);
- `crates/tui/src/create_dialog.rs`: platné názvy obou druhů, odmítnutí
  prázdného/reservovaného/oddělovačového názvu, editace vstupu a mazání chyby,
  názvy dialogů a promptů;
- `crates/tui/src/panel.rs`: `pending_focus` vybere novou položku po výpisu,
  neviditelná položka kurzor nemění;
- `crates/tui/src/app.rs`: požadavek pro aktivní panel a správný adresář,
  neplatný a prázdný název bez požadavku, úspěch zavře dialog a zaměří novou
  položku, existující cíl a chybějící právo ponechají dialog otevřený s cestou,
  zrušení bez požadavku, modalita vůči akcím a myši;
- `crates/tui/src/ui.rs`: vykreslení druhu, vstupu a nápovědy, validační chyby;
- `crates/config/src/{keymap,model}.rs`, `crates/config/tests/example_config.rs`,
  `config.example.toml`: akce `CreateDirectory`, výchozí vazba `Alt+N`, počet
  vazeb 25 a nový klíč v příkladu.

Nové testy E2-T03:

- `crates/tui/src/selection.rs`: masky `*`/`?`, case-insensitive shoda,
  odmítnutí prázdného vzoru, neplatný regex s chybou, case-insensitive regex
  včetně diakritiky, editace dialogu a mazání chyby;
- `crates/tui/src/panel.rs`: maska označí jen viditelné položky, respektuje
  rychlý filtr, inverze přepíná jen viditelné a skryté značky zachová;
- `crates/tui/src/app.rs`: otevření dialogu a aplikace masky, neplatný regex
  ponechá dialog otevřený a značky beze změny, case-insensitive regex,
  zrušení bez změny, inverze s počtem, modalita vůči akcím a myši;
- `crates/tui/src/ui.rs`: vykreslení dialogu s režimem, vstupem a nápovědou,
  vykreslení validační chyby;
- `crates/config/src/{keymap,model}.rs`, `crates/config/tests/example_config.rs`:
  akce `SelectByMask`/`SelectByRegex`/`InvertSelection`, výchozí vazby
  `Alt+M`/`Alt+R`/`Alt+V`, počet vazeb 24, nové klíče v příkladu konfigurace.

Nové testy E2-T02:

- `crates/tui/src/panel.rs`: požadavek na výpis při návštěvě adresáře,
  odmítnutí zastaralého výsledku, zachování starých položek při reloadu,
  mapování metadat na typy a archivy, přesná cesta u non-UTF-8 názvu, symlink
  na adresář s příznakem navigace;
- `crates/tui/src/app.rs`: start obou panelů, `Enter` do adresáře i na soubor
  s poctivým oznámením, `Backspace` do nadřazeného adresáře a zastavení
  v kořeni, zastaralý výpis, chybové oznámení jen pro aktuální adresář,
  refresh obou panelů;
- `crates/tui/src/lib.rs`: načtení skutečného adresáře přes `LocalBackend`
  nad `tempfile` a chybová cesta do stavového řádku.

Nové testy E1-T09:

- `crates/tui/src/config_dialog.rs`: výchozí řádky a hodnoty, navigace
  s clampingem a mazáním chyb, přepínání booleanů, obousměrný cyklus řazení,
  kanonické pořadí sloupců, přepínání profilů, odmítnutí neplatné změny
  profilu s názvem pole;
- `crates/tui/src/input.rs`: překlad `ConfigDialogInput` a ignorování zkratek;
- `crates/tui/src/app.rs`: pracovní kopie a zrušení bez aplikace, synchronizace
  živého `show_hidden`, navigace a editace všech šesti voleb, aplikace do
  shellu (skryté soubory, oba panely, sloupce, oblíbené, keymapa, oznámení),
  odmítnutí neplatného profilu, selhání aplikace s otevřeným dialogem
  a modalita vůči akcím a myši;
- `crates/tui/src/ui.rs`: vykreslení řádků, hodnot a nápovědy o nezměněném
  `config.toml`, upravená hodnota, chybová zpráva místo nápovědy, malý
  terminál;
- `crates/config/src/{model,keymap}.rs`, `crates/config/tests/example_config.rs`:
  akce `ConfigDialog`, vazba `config_dialog`, výchozí `Alt+C`, počet vazeb 21,
  `config.example.toml` s novou vazbou.

Manuální ověření v reálném pty (`pty.fork`, izolovaný `XDG_CONFIG_HOME`
s dočasným `config.toml`, `TIOCSWINSZ` 24×80, aktuální release binárka):

- `Alt+C` otevřel `Configuration (Enter apply, Esc cancel)` s šesti řádky
  a nápovědou, že `config.toml` se nemění;
- `Left`/`Right` změnily skryté soubory, řazení `name` → `size`, oba sloupce
  `no` → `yes` a profil `default` → `mc` v pracovní kopii;
- `Enter` dialog zavřel a ve stavovém řádku se objevilo `hidden shown`,
  `sort size` a oznámení `Configuration applied…`; obsah dočasného
  `config.toml` zůstal bajtově shodný;
- druhé otevření ukázalo aplikované hodnoty, `Right` změnilo skryté soubory
  zpět na `no`, `Esc` dialog zavřel bez ukončení aplikace a bez změny stavu
  panelů;
- závěrečný `Esc` ukončil aplikaci s kódem 0, alternate screen se zapnul
  i vypnul právě jednou a mouse capture (`1000/1002/1006`) se vypnul právě
  jednou.

Nálezy opravené v průběhu:

- clippy odmítl `format!` bez parametrů v patičce dialogu (`useless_format`)
  a `assert_eq!` s booleanem; obojí opraveno v příčině;
- test vykreslení očekával hodnotu bez zarovnání popisků; popsáno přes
  skutečné zarovnání sloupce a ověření hodnot v modelu.

## 5. Známé chyby a blokery

- Žádný blokující rozpor: funkce 158 „Konfigurace příkazů“ byla rozhodnutím
  uživatele vypuštěna a v `SPEC.md` označena jako **Neimplementovat**
  (ADR-022).
- Žádná chyba bránící E2-T13; dřívější konflikt výchozí vazby `chown` vs `cycle_sort` je vyřešen předností explicitní konfigurace (ADR-031).
- Prostředí: chybí systémový `rustfmt` a `clippy` bez `sudo`; řešeno lokálními
  balíčky (viz sekce 4). CI tento problém nemá.
- Vědomá omezení:
  - otevírání přes GIO vyžaduje nainstalované `gio`; chybějící program
    nebo nenulový exit se zobrazí jako oznámení;
  - spuštění externího editoru a potvrzené spuštění programu jsou synchronní
    v event loopu (terminál se dočasně uvolní); dlouhé interaktivní programy
    blokují TUI po dobu svého běhu, což je u terminálového editoru žádoucí;
  - automatická aktualizace panelů po návratu z editoru neprobíhá; změny na
    disku se projeví až dalším výpisem nebo navigací;
  - kopie i přesun jsou synchronní v event loopu; kopie zachovává práva
    a časy souborů a adresářů, ale ne vlastnictví (`chown`) ani časy symlinků;
    dočasné názvy `.rcommander_copy_tmp_*` se při úspěchu i chybě uklízejí;
  - přesun mezi souborovými systémy ověřuje strukturu, typy, velikosti
    souborů a cíle symlinků, neporovnává bajty obsahu (úplnost zajišťuje
    `io::copy` v bezpečné kopii); selhání odstranění zdroje po ověřené kopii
    se ohlásí chybou a zdroj ani cíl se automaticky nemažou;
  - výpis je synchronní v event loopu; u velmi velkých adresářů může krátce
    zdržet překreslení, dlouhé operace budou mít frontu v etapě 7;
  - ne-UTF-8 název se zobrazuje lossy, přesná cesta zůstává v `PanelEntry`;
    řazení a filtr pracují se zobrazeným názvem;
  - automatická aktualizace panelů je funkce 017 (**N**), takže změny
    provedené mimo aplikaci se projeví až další navigací nebo refreshem;
  - dialog konfigurace mění jen běžící relaci a `config.toml` nikdy nezapisuje;
    po restartu se změny neudrží a zapisovač konfigurace není součástí etapy 1;
  - dialog edituje šest voleb (skryté soubory, potvrzení mazání, řazení,
    sloupce `size`/`date`, profil kláves); jednotlivé zkratky, externí editor,
    položky oblíbených adresářů a souběh přenosů zůstávají jen v TOML;
  - vstupy dialogu jsou pevné a nerespektují přemapování navigačních kláves;
    `Ctrl+C` ukončuje vždy před módem dialogu;
  - aplikace řazení z dialogu nastaví oba panely, kdežto `Alt+S` jen aktivní;
  - oblíbené adresáře se načítají jen z konfigurace, interaktivní přidání či
    odebrání zatím neexistuje; cesta v TOML musí být absolutní a UTF-8;
  - historie adresářů je v paměti a neukládá se mezi běhy;
  - příkazová paleta nabízí jen akce vázané v keymapě; otevření běžného
    souboru zatím zobrazí poctivé oznámení, protože GIO přichází až s funkcí
    202;
  - kontextová nabídka je jen na pravé tlačítko myši (bez klávesové zkratky)
    a funguje jen v terminálech, které dodávají události myši;
  - spodní řádek je stavový/ příkazový pruh bez zadávání příkazů; vlastní
    příkazový řádek je funkce 165 (etapa 8);
  - v modálních overlayích a dialogu `Esc` zavírá overlay/dialog; mimo ně
    a režim filtru ukončuje aplikaci, protože další dialogy ještě neexistují;
  - řazení a filtr jsou stav panelu v paměti, neukládají se do konfigurace;
  - datum se zobrazuje v UTC (`YYYY-MM-DD HH:MM`), protože lokální zóna by
    vyžadovala novou závislost;
  - `ratatui` 0.29 místo 0.30 kvůli MSRV 1.85 (ADR-016);
  - režim úprav filtru pohlcuje klávesy, takže `Tab` a další akce fungují až
    po jeho ukončení (kromě `Ctrl+C`);
  - TUI zatím automaticky nesleduje změny `config.toml` za běhu; API
    `ConfigStore::reload` je připravené a testované.

## 6. Technická rozhodnutí

Viz `docs/decisions.md`: ADR-001…ADR-031. Nová v této etapě:

- ADR-011 — `serde` 1.0 + `toml` 1.2;
- ADR-012 — striktní schéma, neznámé klíče jsou chyba;
- ADR-013 — výchozí hodnoty a meze konfigurace;
- ADR-014 — XDG cesta a bezpečný reload;
- ADR-015 — gramatika zkratek, aliasy terminálu, profily `default`/`mc`;
- ADR-016 — `ratatui` 0.29, životní cyklus terminálu, jen ANSI barvy,
  `NO_COLOR`, start jen při terminálovém stdout, dočasné ukončení na `Esc`;
- ADR-017 — čistý view model panelu, definice skrytého souboru, `Alt+H`,
  značky podle jména, společná geometrie render/hit-test, myš a rozsah
  spodního řádku (005 bez zadávání příkazů, to je 165);
- ADR-018 — řazení aktivního panelu, stabilní pořadí a chybějící metadata
  na konci, konfigurace a ořez sloupců, formát velikosti a UTC data,
  nedestruktivní rychlý filtr a režim úprav s `Enter`/`Esc`/`Ctrl+C`;
- ADR-019 — `DirectoryHistory` s `PathBuf`, čištění starého výpisu při změně
  adresáře, `[favorites]` s validací absolutních cest, modální overlaye
  oblíbených a informací o souboru, nové vazby `Alt+Left`/`Alt+Right`/`Alt+B`/
  `Alt+I` a chování `Esc` uvnitř overlayů;
- ADR-020 — paleta jako seznam akcí keymapy s živými zkratkami, fuzzy
  podsekvence, `Ctrl+P` modální režim s `Enter`/`Esc`, pravé tlačítko myši
  a `ContextMenu` ukotvený u ukazatele s clampingem k okrajům, modální pohlcení
  akcí a myši;
- ADR-021 — `ConfigDialog` s pracovní kopií a validací přes
  `Config::validate()`, `Alt+C` modální režim s `Enter` aplikací / `Esc`
  zrušením, aplikace na živý shell včetně obou panelů a keymapy, session-only
  bez zápisu `config.toml`, render s patičkou nebo validační chybou;
- ADR-022 — vypuštění funkce 158 „Konfigurace příkazů“ rozhodnutím uživatele,
  ID ponecháno a označeno **N**, odebráno z rozsahu etapy 1;
- ADR-023 — read-only `FileBackend` (`capabilities`/`list`/`stat`), přesné
  `OsString`/`PathBuf` cesty, `Option<FileMetadata>` bez vymyšlených hodnot,
  klasifikace přes `symlink_metadata`, viditelný přerušený symlink a zápisové
  metody až s jejich implementací;
- ADR-024 — požadavky na výpis v `Panel`, načtení backendem v event loopu,
  aplikace jen pro aktuální cestu, start v pracovním adresáři, `Enter` do
  adresáře a `Backspace` do nadřazeného, lossy zobrazení s přesnou cestou,
  synchronní lokální výpis a `refresh_panels` pro budoucí operace;
- ADR-025 — značky podle přesné cesty, maska `*`/`?`, case-insensitive regex
  přes novou závislost `regex`, výběr jen viditelných položek, inverze se
  zachováním ostatních značek, modální dialog a vazby `Alt+M`/`Alt+R`/`Alt+V`;
- ADR-026 — validace názvu v core nad bajty `OsStr`, backendové
  `create_dir`/`create_file` s create-new sémantikou, `CreateRequest`
  zpracovaný event loopem, chyba v dialogu, `pending_focus` na novou položku,
  vazby `Ctrl+N`/`Alt+N`;
- ADR-027 — přejmenování a kopírování s potvrzenou kolizí, dočasný soubor
  a atomická instalace (`RENAME_NOREPLACE`/`rename`), rekurzivní kopie
  s právy, časy a symlinky, zákaz kopie do sebe včetně symlinkových aliasů,
  úklid dočasných dat při chybě, `RenameRequest`/`CopyRequest`, potvrzovací
  dialog s přesnou cestou a vazby `Ctrl+R`/`Alt+D`;
- ADR-028 — přesun s atomickým rename v rámci systému a ověřenou kopií před
  odstraněním zdroje mezi systémy, čistá orchestratorka v `core::operation`,
  odmítnutí kolizí a přesunu adresáře do sebe před zápisem, `MoveRequest`
  do adresáře druhého panelu, refresh obou panelů a vazba `Alt+P`;
- ADR-029 — trvalé mazání s přesným potvrzením, rekurzivní varování,
  odmítnutí kořene/`.`/`..`, zastavení dávky při první chybě a vazba `Delete`;
- ADR-030 — symbolické a pevné odkazy s create-new sémantikou, typovaná
  `DanglingSymlink` a potvrzením přerušeného odkazu, odmítnutí adresáře
  a `EXDEV` pro pevný odkaz, vazby `Ctrl+L`/`Alt+L`;
- ADR-031 — GIO a externí editor jako program + argumenty bez shellu,
  přesně jedno nahrazení `{path}`, potvrzené `Run` jen pro spustitelné
  soubory, `FileLauncher` oddělený od čistého stavu TUI, dočasné uvolnění
  terminálu a přednost explicitní konfigurace vazeb.

## 7. Další konkrétní krok

Etapa 2 je dokončená a ověřená. Po výslovném schválení uživatele začít
etapou 3 podle `TASKS.md` a `SPEC.md`; bez schválení do další etapy
nepokračovat.
