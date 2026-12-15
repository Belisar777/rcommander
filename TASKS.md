# TASKS.md

Etapy a pořadí odpovídají `SPEC.md` kapitole 8. Úkol je `DONE` jen tehdy, když
prošla jeho akceptační kritéria a testy. Funkce označené ve `SPEC.md` jako **N**
se neimplementují.

## Etapa 0 — Kostra (DONE)

Brána: kompilovatelná binárka, `cargo fmt --check`, `cargo check`, `cargo clippy
-D warnings`, `cargo test --workspace`, `cargo build --release`.

### E0-T01 — Workspace a vrstvy

- Funkce: průřezové (architektura dle `SPEC.md` §4).
- Cíl: založit Rust workspace s crates `core`, `fs-local`, `fs-remote`,
  `archive`, `rename`, `search`, `config`, `tui`, `app`.
- Soubory: `Cargo.toml`, `crates/*/Cargo.toml`, `crates/*/src/lib.rs`.
- Akceptace: `cargo check --workspace --all-targets` projde; každá vrstva má
  vlastní balíček `rcommander-*`.
- Stav: **DONE**.

### E0-T02 — Typované chyby jádra

- Funkce: průřezové (základ pro 023–050, 197).
- Cíl: `CoreError` s kontextem cesty a příčiny, alias `Result<T>`.
- Soubory: `crates/core/src/error.rs`, `crates/core/src/lib.rs`.
- Akceptace: testy ověří text chyby, `source()` u I/O chyby a typy variant;
  žádné `unwrap()` v produkční cestě.
- Stav: **DONE**.

### E0-T03 — Minimální binárka a logování

- Funkce: průřezové (základ pro etapu 1; žádná uživatelská funkce).
- Cíl: spustitelná binárka `rcommander` s `--help`, `--version` a poctivým
  oznámením, že funkce nejsou hotové; logování do stderr přes `tracing`
  s `RUST_LOG`.
- Soubory: `crates/app/src/main.rs`, `crates/app/src/cli.rs`,
  `crates/app/tests/cli.rs`.
- Akceptace: `--version` vypíše název a verzi; neznámý argument skončí kódem 2
  s chybou na stderr; ne-UTF8 argument nepanikaří; testy nekryjí fiktivní
  funkce.
- Stav: **DONE**.

### E0-T04 — Repozitářová hygiena a dokumentace

- Funkce: průřezové.
- Cíl: `.gitignore`, `README.md`, `config.example.toml`, `TASKS.md`,
  `PROGRESS.md`, `docs/architecture.md`, `docs/decisions.md`.
- Akceptace: dokumenty odpovídají `SPEC.md`, neobsahují tajné údaje ani tvrzení
  o nehotových funkcích.
- Stav: **DONE**.

### E0-T05 — Test fixtures a izolace testů

- Funkce: průřezové (základ pro bezpečné testy etap 2–7).
- Cíl: `tests/fixtures/` s dokumentací a test, který fixture kopíruje do
  `tempfile` adresáře; test chybového stavu pro chybějící fixture.
- Soubory: `tests/fixtures/*`, `crates/core/tests/fixtures.rs`.
- Akceptace: testy projdou offline a nezapisují mimo dočasný adresář.
- Stav: **DONE**.

### E0-T06 — CI

- Funkce: průřezové (akceptační scénář 10).
- Cíl: CI workflow spouštějící fmt, check, clippy `-D warnings`, test a release
  build.
- Soubory: `.github/workflows/ci.yml`.
- Akceptace: workflow odpovídá lokálně spouštěným příkazům z `AGENTS.md` §6.
- Stav: **DONE**.

## Etapa 1 — TUI + konfigurace (IN_PROGRESS)

Rozsah dle `SPEC.md`: 001–010, 012–013, 016, 020, 022, 147–154, 156–158, 162,
164.

### E1-T01 — Schéma TOML, výchozí hodnoty a validace

- Funkce: 147, 148, 156, 157.
- Cíl: deklarativní schéma konfigurace s výchozími hodnotami, striktním
  odmítnutím neznámých klíčů a srozumitelnou validací.
- Soubory: `crates/config/src/{lib,error,model}.rs`,
  `crates/config/tests/example_config.rs`, `config.example.toml`.
- Akceptace:
  - prázdný dokument i dokument s částečně vyplněnými sekcemi dává výchozí
    hodnoty;
  - neznámý klíč nebo sekce je odmítnuta s názvem pole;
  - neplatné hodnoty `sort_by`, `layout`, `profile` vypíšou povolené varianty;
  - `transfers.concurrency` mimo rozsah 1–16 je odmítnuto;
  - `external.editor` prázdný, bez `{path}`, obsahující NUL nebo s prázdným
    programem je odmítnut;
  - prázdná zkratka nebo zkratka s řídicím znakem je odmítnuta;
  - serializace a zpětné načtení zachová hodnoty;
  - `config.example.toml` z repozitáře se parsuje a validuje;
  - `config.example.toml` nepoužívá F1–F10.
- Testy: 20 unit testů (`cargo test -p rcommander-config`), 3 integrační testy
  nad příkladem konfigurace.
- Stav: **DONE**.

### E1-T02 — Načtení konfigurace, diagnostika a reload

- Funkce: 147, 148, 162 (bezpečný reload připravuje půdu pro 198).
- Cíl: načíst konfiguraci z XDG cesty, hlásit chyby s cestou a umožnit reload
  bez ztráty poslední dobré konfigurace.
- Soubory: `crates/config/src/load.rs`, `crates/config/tests/load_config.rs`,
  `crates/app/src/main.rs`, `crates/app/tests/config_diagnostics.rs`.
- Akceptace:
  - absolutní `XDG_CONFIG_HOME` vyhrává; relativní/prázdná hodnota se ignoruje
    a použije se `$HOME/.config`; bez obou proměnných je cesta nedostupná;
  - ne-UTF8 cesty zůstávají zachované jako `PathBuf`/`OsStr`;
  - chybějící soubor = výchozí hodnoty bez chyby;
  - nečitelný soubor, nevalidní UTF-8 a neplatný TOML = chyba s cestou;
  - reload aplikuje změnu (`Changed`), beze změny vrací `Unchanged`;
  - chybný reload i zmizení souboru zachovají aktivní konfiguraci;
  - nově vzniklý soubor se po reloadu načte;
  - binárka s neplatnou konfigurací nespadne, vypíše diagnostiku na stderr a
    dál běží;
  - testy používají `tempfile` a izolované `XDG_CONFIG_HOME`, nikdy skutečný
    domovský adresář.
- Stav: **DONE**.

### E1-T03 — Keymap, profily a detekce konfliktů

- Funkce: 003, 150–154.
- Cíl: parsovat klávesové zkratky, sestavit keymapu podle profilu a odmítnout
  konflikty i zkratky, které profil nedoručí.
- Soubory: `crates/config/src/keymap.rs`, `crates/config/src/model.rs`
  (`Config::keymap`), `crates/config/src/error.rs`.
- Akceptace:
  - `Ctrl+P`, `Alt+Enter`, `Shift+Tab`, `F5`, `PageUp`, `Space` se parsují;
  - parsování je case-insensitive, tolerance mezer kolem `+`, kanonický výpis
    se parsuje zpět na stejnou zkratku;
  - aliasy `Ctrl+M`→Enter, `Ctrl+I`→Tab, `Ctrl+H`→Backspace, `Ctrl+[`→Esc
    platí jen pro holý Ctrl;
  - profil `default` odmítne `F1`–`F10` s odkazem na `mc`; `mc` je přijme;
  - konflikt dvou akcí na stejné zkratce je chyba s názvem obsazené akce;
  - přemapování akce uvolní její výchozí zkratku;
  - chybné zkratky (prázdná, neznámý název, dvě klávesy, řídicí znak, `+`)
    jsou odmítnuty se srozumitelnou zprávou;
  - `config.example.toml` zůstává platný.
- Stav: **DONE**.

### E1-T04 — Dvoupanelový TUI shell, barvy z terminálu

- Funkce: 001, 002, 010, 022.
- Cíl: vykreslit dva panely s aktivním panelem, zvýraznit typy souborů
  terminálovými barvami a bezpečně spravovat životní cyklus terminálu.
- Soubory: `crates/tui/src/{lib,app,panel,theme,input,ui}.rs`,
  `crates/tui/Cargo.toml`, `crates/app/src/main.rs`,
  `crates/app/tests/cli.rs`.
- Akceptace:
  - dva panely vedle sebe s titulky, aktivní panel odlišen;
  - `Tab` přepíná aktivní panel přes keymapu z E1-T03;
  - `Esc` ukončí aplikaci, dokud neexistují dialogy; `Ctrl+C` ukončí vždy;
  - barvy jen pojmenované ANSI (žádné RGB), zdroj pravdy je terminál;
  - `NO_COLOR` (neprázdná hodnota) vypne foreground barvy, aktivní panel
    zůstává tučný;
  - typy souborů: adresář modrý tučný, symlink cyan, spustitelný zelený,
    archiv magenta, běžný soubor výchozí;
  - terminál se obnoví při normálním ukončení, chybě i panice
    (`try_init`/`restore` + panic hook);
  - při neterminálovém stdout se TUI nespustí, výstup neobsahuje escape
    sekvence a binárka skončí 0;
  - vykreslení je testované přes `TestBackend`, stav a překlad kláves bez
    terminálu;
  - prázdné panely zobrazují poctivý placeholder, žádná falešná data.
- Stav: **DONE**.

### E1-T05 — Navigace, myš, skryté soubory a spodní řádek

- Funkce: 002, 004, 005, 006 (základ pro 033 bez nároku na její dokončení).
- Cíl: ovladatelný dvoupanelový shell bez výpisu adresáře — pohyb kurzoru,
  označování, přepínač skrytých souborů, myš a spodní stavový/ příkazový
  řádek.
- Soubory: `crates/tui/src/{panel,geometry,app,input,ui,theme,lib}.rs`,
  `crates/config/src/{keymap,model}.rs`, `config.example.toml`,
  `crates/app/src/main.rs`.
- Akceptace:
  - `Up`/`Down`/`PageUp`/`PageDown`/`Home`/`End` hýbou kurzorem aktivního
    panelu; pohyb se zastaví na hranicích a prázdný panel nic nedělá;
  - každý panel má vlastní kurzor, označení i scroll;
  - scroll následuje kurzor, takže vybraná položka zůstává vidět;
  - `Space` označí/odznačí položku pod kurzorem, značky se drží podle jména
    a přežijí skrytí i zobrazení souborů;
  - `Alt+H` (konfigurovatelné `keybindings.toggle_hidden`) přepíná skryté
    soubory v obou panelech; skrytý je název s tečkou na začátku kromě `.`
    a `..`; konflikt vazby je chyba s názvem pole;
  - levé tlačítko myši aktivuje panel a vybere kliknutou viditelnou položku;
    klik na okraj, stavový řádek nebo pod poslední položku kurzor nemění;
  - kolečko myši posouvá panel pod ukazatelem a nemění aktivní panel;
  - myš se zapíná při startu a vypíná při každém ukončení i panice;
  - spodní řádek zobrazuje aktivní panel, pozici (`2/3`), počet označených,
    indikátor skrytých souborů a nápovědu nebo poctivé oznámení;
  - zadávání a spouštění příkazů ve spodním řádku je funkce 165 etapy 8;
    tento úkol dodává jen jeho vykreslenou základnu;
  - vykreslení i hit-test používají stejnou geometrii (`geometry.rs`);
  - žádné souborové I/O, žádná falešná data; prázdný panel dál zobrazuje
    placeholder.
- Stav: **DONE**.

### E1-T06 — Řazení, vlastní sloupce a rychlé filtrování

- Funkce: 007, 008, 009.
- Cíl: řadit položky view modelu panelu, zobrazovat konfigurovatelné sloupce
  s metadaty a filtrovat viditelné položky bez zásahu do zdrojových dat.
- Soubory: `crates/tui/src/{panel,columns,app,input,ui,lib}.rs`,
  `crates/config/src/{keymap,model,lib}.rs`, `config.example.toml`,
  `crates/config/tests/example_config.rs`, `crates/app/src/main.rs`.
- Akceptace:
  - klíče řazení `name`, `size`, `date`, `extension`; adresáře první, názvy
    case-insensitive se stabilním pořadím při shodě, chybějící metadata na konci;
  - `Alt+S` (`keybindings.cycle_sort`) cyklí řazení aktivního panelu a stavový
    řádek ukazuje zvolený klíč;
  - `panels.columns` obsahuje `name` právě jednou, žádné duplicity; výchozí
    `[name]`; volitelné sloupce `size` a `date` se při úzkém panelu zahazují
    od konce;
  - velikost se formátuje binárně (`1.5 KiB`), datum UTC `YYYY-MM-DD HH:MM`,
    chybějící hodnota `-`, ořez názvu respektuje Unicode šířku;
  - rychlé filtrování `Ctrl+F` (`keybindings.quick_filter`) je case-insensitive
    podřetězec názvu nad filtrem skrytých souborů; nemění `entries()`;
  - režim úprav filtru: znaky/`Backspace` editují, `Enter` ponechá, `Esc`
    vymaže a ukončí, `Ctrl+C` ukončí vždy; prázdný filtr nic nefiltruje;
  - vykreslení přes `TestBackend` ověří pořadí, sloupce, úzký panel, prompt,
    aktivní filtr, hlášku bez shod a indikátor řazení;
  - bez souborového I/O a bez nových závislostí.
- Stav: **DONE**.

### E1-T07 — Historie, oblíbené adresáře a informace o souboru

- Funkce: 012, 013, 016.
- Cíl: přidat per-panel historii adresářů, konfigurované oblíbené adresáře
  a přehled metadat aktuální položky bez souborového I/O.
- Soubory: `crates/tui/src/{history,info,panel,app,geometry,ui,lib}.rs`,
  `crates/config/src/{model,keymap,lib}.rs`, `config.example.toml`,
  `crates/config/tests/example_config.rs`, `crates/app/src/main.rs`.
- Akceptace:
  - `DirectoryHistory` ukládá cesty jako `PathBuf` (i non-UTF-8), opakovaná
    návštěva stejného adresáře neduplikuje, návštěva po kroku zpět zkrátí
    dopřednou historii;
  - `Panel::visit_directory` vyčistí starý výpis, značky a filtr a zachová
    klíč řazení; `history_back`/`history_forward` vrací novou cestu;
  - akce `HistoryBack`/`HistoryForward` (`Alt+Left`/`Alt+Right`) mění jen
    aktivní panel a bez další položky zobrazí poctivé oznámení;
  - `[favorites] entries` s validací: neprázdný název bez řídicích znaků,
    unikátní názvy, neprázdná absolutní cesta bez NUL; výchozí seznam je
    prázdný;
  - `Alt+B` otevře modální seznam oblíbených; `Up`/`Down`/`Home`/`End`
    pohybují výběrem, `Enter` přepne aktivní panel do adresáře a zapíše ho
    do historie, `Esc` overlay zavře bez ukončení aplikace; prázdný seznam
    zobrazí oznámení;
  - aktuální adresa aktivního panelu je ve stavovém řádku;
  - `Alt+I` otevře modální informace o aktuální položce (název, typ, velikost,
    datum UTC, přípona, adresář; chybějící hodnoty `-`); bez položky zobrazí
    poctivé oznámení; `Esc`/`Alt+I` overlay zavře bez ukončení aplikace;
  - nové vazby jsou konfigurovatelné, bez F1–F10, konflikty jsou chyba
    s názvem pole;
  - vykreslení přes `TestBackend` ověří cestu ve stavovém řádku, overlay
    oblíbených s výběrem i overlay informací; žádné souborové I/O.
- Stav: **DONE**.

### E1-T08 — Příkazová paleta s fuzzy hledáním a kontextová nabídka

- Funkce: 003, 020.
- Cíl: zpřístupnit všechny akce keymapy z fuzzy filtrovatelné palety a přidat
  kontextovou nabídku pravého tlačítka myši bez souborového I/O.
- Soubory: `crates/tui/src/{palette,input,geometry,app,ui,lib}.rs`,
  `crates/config/src/keymap.rs`, `crates/app/src/main.rs`.
- Akceptace:
  - `CommandItem` nese akci, název a aktuální zkratku z keymapy;
    `all_command_items` vypíše všechny akce keymapy seřazené podle názvu;
  - `fuzzy_score` je případově necitlivá uspořádaná podsekvence znaků,
    zvýhodňuje souvislé shody a začátky slov, prázdný dotaz vrací vše;
  - `Ctrl+P` otevře modální paletu s dotazem; znaky tvoří dotaz, `Backspace`
    maže, `Up`/`Down`/`Home`/`End` navigují, `Enter` spustí vybranou akci
    přes `handle_action`, prázdný výsledek `Enter` nespustí, `Esc` paletu
    zavře bez ukončení aplikace; zkratky panelů se za paletou nepropagují;
  - pravé tlačítko myši aktivuje panel, u položky nastaví kurzor a otevře
    kontextovou nabídku; nad položkou obsahuje `open`, `toggle selection`,
    `file info` a další akce, nad prázdným panelem jen akce panelu;
  - nabídka je ukotvená u ukazatele a `geometry::context_menu_area` ji udrží
    uvnitř terminálu; `Up`/`Down`/`Home`/`End`/`Enter`/`Esc` ji ovládají,
    levý klik ji zavře; modální overlaye pohlcují myš;
  - vykreslení přes `TestBackend` ověří paletu (dotaz, zkratky, prázdný
    výsledek, malý terminál) i kontextovou nabídku (u ukazatele i okraje);
    žádné souborové I/O.
- Stav: **DONE**.

### E1-T09 — TUI dialog konfigurace

- Funkce: 164.
- Cíl: přidat modální dialog konfigurace nad pracovní kopií `Config` bez
  souborového I/O, s validací a bez závislosti na F-klávesách.
- Soubory: `crates/tui/src/{config_dialog,input,app,ui,lib}.rs`,
  `crates/config/src/{keymap,model}.rs`, `crates/config/tests/example_config.rs`,
  `config.example.toml`, `crates/app/src/main.rs`.
- Akceptace:
  - `ConfigDialog` drží pracovní kopii `Config`; `rows()` nabízí nastavení
    skrytých souborů, potvrzení mazání, řazení, sloupce `size`/`date` a profil
    kláves s aktuálními hodnotami working copy;
  - `change` validuje klon přes `Config::validate()`; neplatná kombinace
    (např. přepnutí na `default` s vazbou `F1`) vrátí `false`, zachová
    předchozí hodnotu a uloží chybu s názvem pole;
  - výchozí vazba `Alt+C` a akce `Action::ConfigDialog` otevře modální dialog;
    `Up`/`Down`/`Home`/`End` navigují, `Left`/`Right`/`Space` mění hodnotu,
    `Enter` aplikuje a zavře, `Esc` zruší bez ukončení aplikace; ostatní akce
    a myš dialog pohlcuje; `Ctrl+C` ukončuje vždy;
  - potvrzení ověří celou konfiguraci a keymapu, přepíše živý shell (skryté
    soubory, řazení obou panelů, sloupce, oblíbené adresáře, keymapu) a zobrazí
    oznámení, že změna platí pro tento běh a `config.toml` zůstal nedotčen;
    při chybě zůstane dialog otevřený s chybou;
  - vykreslení přes `TestBackend` ověří řádky, hodnoty, nápovědu o nezměněném
    souboru, validační chybu a malý terminál; žádné souborové I/O;
  - manuální pty test ověří otevření, editaci, aplikaci, zrušení a obnovení
    terminálu.
- Stav: **DONE**.

**Otevřený rozpor před uzavřením etapy 1:** `SPEC.md` §8 uvádí v rozsahu
etapy 1 také funkci 158 „Konfigurace příkazů“, ale členění E1-T01…T09 ji
nepokrývá a v `SPEC.md` není její rozsah blíže určen. Bez rozhodnutí
uživatele není etapa 1 uzavřená a etapa 2 nezačíná.

## Etapy 2–9

Zatím nerozčleněné na úkoly; čekají na dokončení a schválení etapy 1.
Rozsah a pořadí určuje `SPEC.md` kapitola 8.
