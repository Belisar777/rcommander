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

## Etapa 1 — TUI + konfigurace (DONE)

Rozsah dle `SPEC.md`: 001–010, 012–013, 016, 020, 022, 147–154, 156–157, 162,
164. Funkce 158 byla rozhodnutím uživatele vypuštěna a v `SPEC.md` je
označená jako **Neimplementovat** (ADR-022).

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

Všechny úkoly etapy 1 (E1-T01…E1-T09) jsou **DONE**; etapa 1 je uzavřená.
Etapa 2 nezačíná bez dalšího pokynu uživatele.

## Etapa 2 — Lokální soubory (DONE s výhradou)

Rozsah dle `SPEC.md` §8: 023–027, 030, 032–044, 049–050, 132, 202. Etapa
začíná backendem a výpisem adresáře, teprve potom přibývají zápisy. Každá
operace se soubory musí mít test běžného průchodu, chybového stavu a izolaci
přes `tempfile`; nikdy se netestuje na skutečných uživatelských datech.
**Výjimka (audit 2026-12-22):** E2-T11 a E2-T12 nesplňují akceptaci a nejsou
`DONE`; jsou uvedeny níže jako částečně implementované.

### E2-T01 — Rozhraní backendu, výpis a metadata lokálního adresáře

- Funkce: průřezové (data pro 007, 008, 016; základ 023–044, 049).
- Cíl: stabilizovat `FileBackend` v jádru a implementovat bezpečný read-only
  výpis a `stat` pro lokální souborový systém včetně symlinků a non-UTF-8
  názvů.
- Soubory: `crates/core/src/{lib,backend,error}.rs`,
  `crates/fs-local/src/{lib,backend}.rs`, `crates/fs-local/Cargo.toml`,
  `docs/architecture.md`, `docs/decisions.md`.
- Akceptace:
  - `FileEntry` nese přesný `PathBuf` a `OsString` název; zobrazení může být
    lossy, operace nikdy;
  - `FileMetadata` nese typ, velikost, čas změny, režimová práva, uid/gid,
    cíl symlinku a příznak „cíl je adresář“; chybějící metadata jsou
    `Option`, ne vymyšlené hodnoty;
  - `LocalBackend::list` vrací i skryté položky, ne `.`/`..`, a nikdy
    nezahrne cestu mimo uvedený adresář;
  - symlink na adresář je rozpoznán pro navigaci, přerušený symlink zůstane
    zobrazen s neznámým cílem;
  - adresář bez oprávnění, neexistující cesta a soubor místo adresáře vrátí
    `CoreError` s cestou a příčinou;
  - `Capabilities` poctivě deklarují jen implementované schopnosti;
  - testy pokryjí běžný soubor, adresář, spustitelný soubor, skrytý soubor,
    symlink, přerušený symlink, non-UTF-8 název a chybové stavy.
- Stav: **DONE**.

### E2-T02 — Výpis adresáře v panelech, Enter a nadřazený adresář

- Funkce: 001, 002, 006, 012, 013 (reálná data), průřezově 007, 008, 016.
- Cíl: naplnit oba panely skutečným výpisem, navigovat Enterem do adresáře
  a `Backspace` do nadřazeného adresáře, bez blokování a bez falešných dat.
- Soubory: `crates/tui/src/{app,panel,lib,ui}.rs`, `crates/app/src/main.rs`,
  `crates/tui/Cargo.toml`, `crates/tui/src/theme.rs`.
- Akceptace:
  - start načte aktuální adresář do obou panelů; chyba výpisu zobrazí
    srozumitelné oznámení a prázdný panel, nikdy pád;
  - `Enter` na adresáři nebo symlinku na adresář vstoupí dovnitř, na souboru
    zobrazí poctivé oznámení (otevření přes GIO je E2-T13);
  - `Backspace` přejde do nadřazeného adresáře, v kořeni zobrazí oznámení;
  - výpis se načítá přes `FileBackend`, zastaralý výsledek se zahodí podle
    cesty, historie a oblíbené adresáře výpis obnoví;
  - metadata se promítnou do sloupců velikosti/data, řazení a informací
    o souboru; non-UTF-8 název se zobrazí lossy, ale cesta zůstane přesná;
  - přesun kurzoru, značky, filtr a scroll zůstávají funkční;
  - testy s `tempfile` ověří načtení, vstup/výstup, chybu oprávnění
    a nezobrazení zastaralého výpisu; vykreslení přes `TestBackend`.
- Stav: **DONE**.

### E2-T03 — Výběr podle masky, regexu a inverze

- Funkce: 033, 034, 035, 036.
- Cíl: rozšířit označování z `Space` na dávkový výběr bez zásahu do souborů.
- Soubory: `crates/tui/src/{selection,app,input,ui}.rs`,
  `crates/config/src/{keymap,model}.rs`, `config.example.toml`.
- Akceptace:
  - maska podporuje `*`, `?` a je case-insensitive podle názvu, ne cesty;
  - regex je validován před aplikací, neplatný vzor zobrazí chybu a výběr
    nezmění;
  - inverze přepne jen viditelné položky podle aktuálního filtru a skrytých
    souborů; prázdný panel nic nemění;
  - nové akce jsou v keymapě a paletě, bez F1–F10 a s detekcí konfliktů;
  - testy pokryjí masky, neplatný regex, inverzi, skryté položky a filtry.
- Stav: **DONE**.

### E2-T04 — Vytvoření adresáře a prázdného souboru

- Funkce: 026, 027.
- Cíl: bezpečně vytvořit adresář nebo prázdný soubor v aktivním panelu.
- Soubory: `crates/core/src/backend.rs`, `crates/fs-local/src/backend.rs`,
  `crates/tui/src/{dialog,app,input,ui}.rs`.
- Akceptace:
  - vstupní dialog ověří prázdný název, `/`, NUL a existující cíl; chyba
    zůstane v dialogu a nic se nevytvoří;
  - vytvoření používá `create_dir`/`OpenOptions::create_new`, nikdy tiše
    nepřepíše existující soubor;
  - po úspěchu se panel obnoví a kurzor zůstane na vzniklé položce, pokud
    ji filtr nevyřadí;
  - testy pokryjí úspěch, existující cíl, neplatný název, chybějící práva
    a refresh panelu.
- Stav: **DONE**.

### E2-T05 — Přejmenování s kontrolou kolizí

- Funkce: 025, 049 (bezpečná náhrada).
- Cíl: přejmenovat jednu položku včetně potvrzení nahrazení a bez ztráty dat.
- Soubory: `crates/core/src/backend.rs`, `crates/fs-local/src/backend.rs`,
  `crates/tui/src/{dialog,app,input,ui}.rs`.
- Akceptace:
  - nový název nesmí obsahovat `/` ani NUL a nesmí být prázdný;
  - existující cíl vyžádá potvrzení s přesnou cestou; odmítnutí nic nezmění;
  - přejmenování v rámci stejného adresáře je atomické, selhání zachová zdroj;
  - testy pokryjí úspěch, kolizi, odmítnutí, neplatný název a chybu oprávnění.
- Stav: **DONE**.

### E2-T06 — Kopírování souborů a adresářů

- Funkce: 023, 049 (dočasný soubor a atomická náhrada), 041 (zachování
  symlinků při kopii).
- Cíl: kopírovat soubory i rekurzivně adresáře s průběhem a bez poškození
  cíle při chybě.
- Soubory: `crates/core/src/{backend,operation}.rs`,
  `crates/fs-local/src/{backend,copy}.rs`, `crates/tui/src/{app,ui}.rs`.
- Akceptace:
  - soubor se zapisuje do dočasného souboru ve stejné cílové složce a po
    úspěšném dokončení se atomicky přejmenuje; při chybě zůstane původní cíl
    nedotčen a dočasný soubor se uklidí;
  - rekurzivní kopie zachová strukturu, práva a časy; symlink se kopíruje
    jako symlink, ne jako jeho cíl;
  - kopie do sebe sama (`dir` → `dir/sub`) je odmítnuta před zápisem;
  - kolize se řeší potvrzením/odmítnutím, nikdy tichým přepsáním;
  - testy pokryjí soubor, adresář, symlink, kolizi, chybu uprostřed kopie,
    neexistující zdroj a zákaz rekurze do sebe.
- Stav: **DONE**.

### E2-T07 — Přesun souborů a adresářů

- Funkce: 024, 049.
- Cíl: přesunout položku atomicky v rámci systému a bezpečně mezi systémy.
- Soubory: `crates/core/src/{backend,operation}.rs`,
  `crates/fs-local/src/backend.rs`, `crates/tui/src/app.rs`.
- Akceptace:
  - stejný souborový systém použije `rename`; selhání zachová zdroj;
  - mezi systémy se nejprve ověří dokončená kopie, teprve potom se odstraní
    zdroj; selhání kopie zdroj neodstraní;
  - kolize a přesun adresáře do sebe sama jsou odmítnuty před zápisem;
  - testy pokryjí oba režimy, kolizi, chybu kopie a refresh obou panelů.
- Stav: **DONE**.

### E2-T08 — Trvalé mazání s potvrzením

- Funkce: 030, 032.
- Cíl: mazat jednotlivé i označené položky trvale, s přesným potvrzením
  a bez Undo.
- Soubory: `crates/core/src/{backend,operation}.rs`,
  `crates/fs-local/src/backend.rs`, `crates/tui/src/{dialog,app,ui}.rs`.
- Akceptace:
  - potvrzení vypíše počet položek a přesný cíl; rekurzivní mazání je
    výslovně zvýrazněno;
  - odmítnutí, `Esc` i `Ctrl+C` nic nesmažou;
  - mazání je trvalé, nikdy nepoužívá koš a nenabízí Undo;
  - selhání uprostřed vrátí chybu s cestou a nesmaže další položky bez
    vědomí uživatele;
  - testy pokryjí soubor, neprázdný adresář, označené položky, odmítnutí,
    chybu oprávnění a prázdný výběr.
- Stav: **DONE**.

### E2-T09 — Symbolické a pevné odkazy

- Funkce: 041, 042.
- Cíl: vytvořit symlink a hardlink s ověřením cíle a bez tichého přepsání.
- Soubory: `crates/core/src/{backend,error}.rs`, `crates/fs-local/src/backend.rs`,
  `crates/tui/src/{link_dialog,input,app,ui,lib}.rs`, `crates/config/src/{keymap,model}.rs`.
- Akceptace:
  - symlink může být relativní i absolutní a nesmí přepsat existující cestu;
  - hardlink odmítne adresář a nepřekročí souborový systém bez jasné chyby;
  - přerušený symlink lze vytvořit jen po výslovném potvrzení;
  - testy pokryjí oba typy, existující cíl, adresář u hardlinku a chybu
    oprávnění.
- Stav: **DONE**.

### E2-T10 — chmod a chown

- Funkce: 043, 044.
- Cíl: změnit režimová práva a vlastníka s validací a bez tichého selhání.
- Soubory: `crates/core/src/backend.rs`, `crates/fs-local/src/backend.rs`,
  `crates/tui/src/{permission_dialog,app,ui}.rs`.
- Akceptace:
  - chmod přijímá osmičkový režim 0–7777, zobrazí výsledná práva;
  - chown přijímá číselné uid/gid a chybu oprávnění hlásí s cestou;
  - operace respektuje symlink (mění cíl, ne odkaz, pokud to odpovídá akci);
  - testy pokryjí platný režim, neplatný zápis, neexistující cestu a chybu
    oprávnění.
- Stav: **DONE**.

### E2-T11 — Kopírování názvů a cest do schránky

- Funkce: 037, 038, 040.
- Cíl: zkopírovat název, absolutní cestu a názvy označených položek.
- Soubory: `crates/tui/src/{clipboard,app,ui}.rs`,
  `crates/config/src/{keymap,model}.rs`, `config.example.toml`.
- Akceptace:
  - používá se OSC 52 bez nové systémové závislosti; nepodporující terminál
    dostane poctivé oznámení;
  - název je přesný `OsString` převedený lossy jen pro přenos, absolutní
    cesta je `PathBuf` bez `.`/`..`;
  - výběr označených je seřazený a oddělený novým řádkem;
  - testy ověří kódování OSC 52, prázdný výběr a non-UTF-8 název.
- Stav: **TODO** (částečná implementace; audit 2026-12-22). `clipboard.rs`
  používá `wl-copy`/`xclip` místo OSC 52, nemá testy a chybu ignoruje;
  `open_copy_dialog` v `app.rs` navíc u CopyName/CopyPath/CopyMarked otevře
  i `CopyDialog`, chybu schránky ignoruje a hlásí úspěch i při selhání.
  Akceptace tedy není splněna a úkol nelze vést jako `DONE`.

### E2-T12 — Undo poslední vratné operace

- Funkce: 050.
- Cíl: vrátit poslední přejmenování nebo kopii; mazání Undo nemá.
- Soubory: `crates/core/src/journal.rs`, `crates/tui/src/{app,ui}.rs`.
- Akceptace:
  - journal drží jen poslední operaci a jen vratné typy;
  - Undo přejmenování vrátí původní názvy, Undo kopie odstraní vytvořené
    položky a nikdy nesáhne na původní zdroj;
  - po trvalém mazání je Undo nedostupné s poctivým oznámením;
  - testy pokryjí úspěch, konflikt při návratu, prázdný journal a mazání.
- Stav: **TODO** (částečná implementace; audit 2026-12-22). Undo funguje jen
  pro dávku hromadného přejmenování (`Action::Undo` čte pouze
  `Journal::batch_rename`); `Journal::record` se v produkčním kódu nevolá
  (jen v testech) a `Journal::undo` pro `UndoType::Rename`/`Copy` nic
  neprovádí (vrací `Ok(())` bez změny). Běžné přejmenování/kopie tedy Undo
  nemají a akceptace není splněna.

### E2-T13 — Otevření přes GIO a externí editor

- Funkce: 132, 202.
- Cíl: otevřít soubor v systémové asociaci přes `gio open` a spustit
  nakonfigurovaný externí editor bez shellu.
- Soubory: `crates/app/src/{launch,main}.rs`, `crates/config/src/model.rs`,
  `crates/tui/src/{app,ui}.rs`, `docs/security.md`.
- Akceptace:
  - `gio open` se spouští jako program + argument, bez shellu a interpolace;
  - spustitelný soubor se Enterem nespustí automaticky, explicitní akce
    Spustit je oddělená a potvrzená;
  - externí editor nahradí `{path}` přesně jednou a chybějící program
    zobrazí chybu, ne pád;
  - testy s falešným `gio`/editorem v izolovaném `PATH` ověří argumenty,
    nenulový exit kód a odmítnutí nebezpečné cesty.
- Stav: **DONE**.

Po dokončení E2-T13 proběhne regresní ověření etap 0–2, aktualizace
`PROGRESS.md`, `docs/architecture.md` a release build. Etapa 3 nezačne bez
výslovného schválení.

## Etapa 3 — Přejmenování (DONE)

Funkční rozsah: 051–057, 059–065, 070–072 (`SPEC.md` §3.3, §6, §7 scénář 4).
Funkce 058 (regex v přejmenování) ani 066–069 se neimplementují.

### E3-T01 — Pravidla hromadného přejmenování

- Funkce: 051, 053, 054, 055, 056, 057, 059, 060, 061, 062, 063, 064, 065, 070.
- Cíl: čistý transformační engine v `crates/rename` aplikuje řetěz pravidel
  v zadaném pořadí na název a vrací nový název nebo typovanou chybu.
- Soubory: `crates/rename/src/{lib,rules}.rs`, `Cargo.toml`.
- Akceptace:
  - prefix, suffix, číslování se začátkem a šířkou, nahrazení a odstranění
    podřetězce, malá/velká písmena, odstranění diakritiky, mezery → pomlčky,
    odstranění nežádoucích znaků, změna přípony a datum z času změny
    v explicitním formátu;
  - pravidla se řetězí v zadaném pořadí (změna pořadí změní výsledek);
  - prázdný podřetězec, neplatný formát data i chybějící čas změny vrátí
    srozumitelnou chybu, ne tiché ignorování;
  - testy pokryjí každé pravidlo, řetězení, diakritiku (scénář 4), datum,
    číslování s nulami a chybové vstupy.
- Stav: **DONE**.

### E3-T02 — Náhled, kolize, duplicity a plán přes dočasné názvy

- Funkce: 052, 072.
- Cíl: z kandidátů a seznamu existujících názvů sestavit náhled starý →
  nový a bezpečný plán; kolize, duplicity, neplatné názvy a non-UTF-8 názvy
  operaci zablokují.
- Soubory: `crates/rename/src/{lib,plan}.rs`.
- Akceptace:
  - náhled obsahuje každý kandidát, starý i nový název a příznak změny;
  - cílový název, který patří nezměněné položce nebo existujícímu souboru,
    je kolize; přesun na jméno jiné měněné položky (včetně cyklu A ↔ B)
    je povolen pouze přes unikátní dočasné názvy;
  - duplicity cílových jmen, neplatné názvy (prázdný, `.`, `..`, `/`, NUL)
    a non-UTF-8 vstup jsou ohlášeny s přesnou položkou a plán je neplatný;
  - plán obsahuje přesnou sekvenci kroků (`source` → dočasný → cíl) a
    testy pokryjí cyklus A ↔ B, řetěz A→B→C, sebe-přejmenování, kolizi,
    duplicitu, neplatný název a nezměněnou položku.
- Stav: **DONE**.

### E3-T03 — Provedení plánu, obnova při chybě a Undo

- Funkce: 051, 071.
- Cíl: provést plán přes `FileBackend::rename` bez přepisování; při selhání
  vrátit již přesunuté položky a přesně popsat stav; uložit Undo dávky.
- Soubory: `crates/rename/src/{lib,execute}.rs`, `crates/core/src/journal.rs`.
- Akceptace:
  - provedení každého kroku používá `replace == false` a chyba backendu
    nezastaví pokus o obnovu už přesunutých položek;
  - výsledek selhání obsahuje selhaný krok, příčinu, výsledek obnovy a přesný
    stav každé položky (původní cesta, aktuální cesta, obnoveno ano/ne);
  - úspěšné provedení vrátí seznam změn pro Undo; testy s reálným
    `TempDir` pokryjí úspěch, cyklus A ↔ B, chybu v první i druhé fázi,
    obnovu a neúplnou obnovu s přesně popsaným stavem.
- Stav: **DONE**.

### E3-T04 — TUI dialog hromadného přejmenování, preview a Undo

- Funkce: 051, 052, 071, 072.
- Cíl: dialog pro skládání a řazení pravidel s živým náhledem, potvrzením
  a akcí Undo; napojení na backend a obnovení panelu.
- Soubory: `crates/tui/src/{app,batch_rename_dialog,input,lib,ui}.rs`,
  `crates/config/src/{keymap,model}.rs`, `config.example.toml`.
- Akceptace:
  - akce `BatchRename` (`Ctrl+Shift+R`) otevře dialog nad označenými
    položkami (jinak nad aktuální položkou), ukazuje pravidla v pořadí a
    živý náhled starý → nový;
  - přidání, úprava, smazání a změna pořadí pravidla; Enter při neplatném
    plánu nebo beze změn dialog neopustí a zobrazí důvod;
  - potvrzení vytvoří požadavek, event loop plán provede přes backend,
    úspěch zavře dialog, obnoví panel a nabídne Undo (`Ctrl+Z`);
  - Undo po úspěchu vrátí původní názvy, kolizi při návratu ohlásí s cestou,
    po trvalém mazání hlásí, že Undo není k dispozici;
  - testy pokryjí ovládání dialogu, neplatné vstupy, potvrzení, úspěch,
    selhání, Undo i klávesové mapování a `config.example.toml`.
- Stav: **DONE**.

### E3-T05 — Akceptační scénář, dokumentace a regresní ověření

- Funkce: 051–057, 059–065, 070–072.
- Cíl: ověřit scénář 4 ze `SPEC.md`, popsat engine a bezpečnost a projít
  povinné kontroly celého workspace.
- Soubory: `docs/{architecture,decisions}.md`, `README.md`, `TASKS.md`,
  `PROGRESS.md`, testy v `crates/rename` a `crates/tui`.
- Akceptace:
  - test se `Žlutá fotka 1.jpg` a `Žlutá fotka 2.jpg` s odstraněním
    diakritiky, mezerami → pomlčkami a prefixem ověří přesný náhled,
    zablokování kolizních názvů a Undo obnovující původní názvy;
  - chování je zdokumentované včetně formátu data (UTC), číslování a Undo;
  - `cargo fmt --all -- --check`, `cargo check --workspace --all-targets`,
    `cargo clippy --workspace --all-targets -- -D warnings`,
    `cargo test --workspace` a `cargo build --release` projdou.
- Stav: **DONE**.

## Etapa 4 — Vyhledávání a metadata (DONE)

Funkční rozsah: 015, 036, 046, 073–084, 086–089, 140–142, 145, 180–181,
192–194 (`SPEC.md` §3.4, §3.7, §3.9, §3.10 a §8). Funkce 085 je
**Neimplementovat**. Funkce 036 (výběr podle regexu) je hotová z etapy 2
a regresně ověřena v E4-T07/T08. Všechny úkoly E4-T01 až E4-T08 jsou
**DONE** (2026-12-19).

### E4-T01 — Vyhledávací engine a filtry

- Funkce: 073–081, 088, 089.
- Cíl: čistý engine v `crates/search` pro rychlé (nerekurzivní) i rekurzivní
  hledání podle názvu, masky, obsahu, regexu, velikosti, data a přípony;
  volitelné použití `ripgrep` a `fd` bez shellu.
- Soubory: `crates/search/src/{lib,error,walk,query,tools}.rs`,
  `crates/search/Cargo.toml`.
- Akceptace:
  - rekurzivní průchod nerespektuje symlinky jako adresáře (žádné cykly),
    skryté položky zahrne jen na vyžádání a chyby nesou přesnou cestu;
  - každý filtr funguje samostatně i v kombinaci, výsledky mají přesnou cestu,
    relativní zobrazení a metadata; limit výsledků je jasně oznámen;
  - obsahové hledání přeskočí binární soubory a ohlásí číslo řádku a úryvek;
  - volitelný `ripgrep`/`fd` se spouští jen jako program + argumenty, chybějící
    program je srozumitelná chyba a vypnutá volba použije interní engine;
  - testy pokryjí všechny filtry, kombinace, rekurzi, symlinkový cyklus,
    binární obsah, limit i falešné skripty `rg`/`fd`.
- Testy: 23 testů v `rcommander-search` (`cargo test -p rcommander-search`).
- Stav: **DONE**.

### E4-T02 — Duplicity, prázdné adresáře a největší soubory

- Funkce: 082–084, 192.
- Cíl: najít obsahově shodné soubory, prázdné adresáře a největší soubory.
- Závislosti: E4-T01.
- Soubory: `crates/search/src/{lib,error,duplicates,analysis}.rs`, testy.
- Akceptace:
  - duplicity se seskupí podle přesné velikosti a obsahu (ne jen hashe),
    prázdné soubory se do duplicit nezahrnou a výstup je deterministicky
    seřazený;
  - prázdné adresáře respektují skutečný obsah včetně skrytých souborů a
    nehlásí kořen jako prázdný adresář;
  - největší soubory jsou seřazené sestupně podle velikosti s limitem;
  - testy pokryjí shodné/rozdílné soubory, různé velikosti, prázdné adresáře,
    symlinky, chyby s přesnou cestou a limit.
- Stav: **DONE**.

### E4-T03 — Využití disku, volné místo, analýza a velikosti na pozadí

- Funkce: 180, 181, 193, 194.
- Cíl: spočítat velikost adresáře, volné místo souborového systému, analyzovat
  obsazení místa a počítat velikosti adresářů mimo render smyčku.
- Závislosti: E4-T01.
- Soubory: `crates/search/src/{lib,space,worker}.rs`, `crates/tui/src/lib.rs`.
- Akceptace:
  - rekurzivní velikost nerespektuje symlinky jako obsah adresáře a chyby
    ohlásí s přesnou cestou;
  - volné místo použije `statvfs` a vrátí celkovou, volnou i dostupnou
    kapacitu bez vymyšlených hodnot;
  - analýza obsazení místa vrátí celkovou velikost, počet souborů/adresářů,
    největší soubory a souhrn podle přípon;
  - výpočet velikostí adresářů probíhá v pracovním vlákně s výsledky přes
    kanál a UI zůstává responzivní (ověřeno testem kanálu a aplikace výsledků);
  - testy pokryjí symlinky, chyby, `statvfs`, worker a omezení velikosti.
- Stav: **DONE** — engine i kanál ve `crates/search`, výsledky se v TUI
  doplňují do panelů na pozadí (E4-T07).

### E4-T04 — Porovnání adresářů a souborů

- Funkce: 046, 140.
- Cíl: porovnat dva adresáře (pouze vlevo/vpravo/rozdílné) a dva soubory
  (obsah a jednoduchý řádkový výstup).
- Závislosti: E4-T01.
- Soubory: `crates/search/src/{lib,compare}.rs`, testy.
- Akceptace:
  - porovnání adresářů respektuje typ, velikost a obsah souborů, nerekurzuje
    symlinky a výstup je deterministický;
  - porovnání souborů rozpozná shodné, rozdílné a chybějící soubory a vrátí
    srozumitelný řádkový výstup změn (bez externího nástroje);
  - testy pokryjí shodné, rozdílné, chybějící, binární a vnořené položky.
- Stav: **DONE**.

### E4-T05 — Textové náhledy, Markdown, JSON a detekce kódování

- Funkce: 015, 141, 142, 145.
- Cíl: čistý náhledový engine pro textové a metadatové výpisy bez interního
  prohlížeče, obrázků nebo PDF.
- Závislosti: E4-T01.
- Soubory: `crates/search/src/{lib,preview}.rs`, testy.
- Akceptace:
  - detekce kódování rozpozná UTF-8 (s BOM i bez), UTF-16 LE/BE s BOM,
    ASCII a binární/neznámý obsah; převede text bez ztráty do UTF-8;
  - náhled omezí načtený obsah i počet řádků, označí zkrácení a u binárních
    souborů vrátí metadatový výpis místo textu;
  - Markdown a JSON se zobrazí jako textový výpis (bez renderování
    dokumentu), adresář vrátí metadatový souhrn;
  - testy pokryjí kódování, velký soubor, binární data, Markdown, JSON,
    adresář a chybějící cestu.
- Stav: **DONE**.

### E4-T06 — TUI vyhledávací dialog, uložené filtry a virtuální panel

- Funkce: 073–084, 086–089, 192.
- Cíl: modální dialog pro režimy hledání, uložení filtru, spuštění na pozadí
  a zobrazení výsledků ve virtuálním panelu s navigací.
- Závislosti: E4-T02, E4-T03, E4-T04, E4-T05.
- Soubory: `crates/tui/src/{search_dialog,results,input,app,lib,ui}.rs`,
  `crates/config/src/{keymap,model}.rs`, `config.example.toml`.
- Akceptace:
  - `Action::Search` otevře dialog s režimy název, maska, obsah, regex,
    velikost, datum, přípona, duplicity, prázdné adresáře, největší soubory,
    využití disku, volné místo, analýza místa, porovnání adresářů a souborů;
    režimy se ovládají bez F1–F10 a jsou dostupné z palety;
  - výsledky se zobrazí ve virtuálním panelu, šipky/PageUp/PageDown/Home/End
    v něm navigují, `Enter` otevře umístění výsledku v aktivním panelu, `Esc`
    panel zavře; chyby a prázdné výsledky mají srozumitelné hlášení;
  - hledání běží v pracovním vlákně a UI mezitím přijímá vstup; volitelné
    `rg`/`fd` se řídí konfigurací;
  - uložené filtry (086) se bezpečně validují a ukládají bez ztráty dat;
  - testy pokryjí ovládání dialogu, parsování velikosti/data, ukládání filtrů,
    virtuální panel, běh přes kanál, klávesové mapování a `config.example.toml`.
- Stav: **DONE** — `search_dialog.rs`, `search_worker.rs`, `virtual_panel.rs`
  zapojeny v `input.rs`, `app.rs`, `ui.rs` a `lib.rs`; 381 testů TUI prošlo.

### E4-T07 — Rychlý náhled, porovnání a velikosti adresářů v TUI

- Funkce: 015, 036, 046, 140, 180–181, 193–194.
- Cíl: napojit náhled do druhého panelu, akce porovnání/analýzy a načítání
  velikostí adresářů na pozadí do panelů.
- Závislosti: E4-T03, E4-T04, E4-T05, E4-T06.
- Soubory: `crates/tui/src/{app,panel,lib,ui,input}.rs`,
  `crates/config/src/{keymap,model}.rs`, `config.example.toml`.
- Akceptace:
  - `Action::QuickPreview` zobrazí textový/metadatový náhled aktuální položky
    v druhém panelu, druhý stisk/Esc jej zavře; žádný interní prohlížeč ani
    obrázky/PDF; výchozí vazba nepoužívá F1–F10;
  - velikosti adresářů se doplní do panelu po dokončení workeru ve vlákně,
    mezitím zůstává UI responzivní;
  - porovnání adresářů/souborů, využití disku, volné místo a analýza místa
    jsou dostupné z dialogu/palety, chyby nesou přesnou cestu;
  - testy pokryjí náhled ve vykreslení, zavření Esc, aktualizaci velikostí,
    volby a regresní ověření výběru podle regexu (036).
- Stav: **DONE** — `QuickPreview` v druhém panelu, worker velikostí adresářů
  v event loopu, testy vykreslení/náhledu/Esc/velikostí a regrese regexu.

### E4-T08 — Akceptační scénáře, dokumentace a regresní ověření

- Funkce: 015, 036, 046, 073–084, 086–089, 140–142, 145, 180–181,
  192–194.
- Cíl: ověřit scénáře etapy 4, popsat limity a projít povinné kontroly.
- Závislosti: E4-T02 až E4-T07.
- Soubory: `docs/{architecture,decisions,keybindings}.md`, `README.md`,
  `TASKS.md`, `PROGRESS.md`.
- Akceptace:
  - integrační testy v `crates/search` a `crates/tui` pokryjí hledání,
    duplicity, velikosti na pozadí, porovnání, náhledy a omezení velikosti;
  - dokumentace popíše formáty filtrů, limity, volitelné `rg`/`fd`,
    kódování a chování virtuálního panelu;
  - `cargo fmt --all -- --check`, `cargo check --workspace --all-targets`,
    `cargo clippy --workspace --all-targets -- -D warnings`,
    `cargo test --workspace` a `cargo build --release` projdou.
- Stav: **DONE** — integrační testy `crates/search/tests/acceptance.rs`
  (3 testy) a `crates/tui/tests/acceptance.rs` (4 testy), dokumentace
  formátů/limitů/`rg`/`fd`/kódování/virtuálního panelu v `docs/` a `README.md`.
  `cargo fmt --all -- --check`, `cargo check --workspace --all-targets`,
  `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test
  --workspace` (703 testů) a `cargo build --release` prošly (rustfmt/clippy
  doplněny lokálně do `~/.local/bin`, viz `PROGRESS.md`).

## Etapa 5 — Archivy (DONE)

Funkční rozsah: 090–093, 095–096, 099–103, 105–107 (`SPEC.md` §3.5 a §8).
Funkce 094 (TAR.ZST), 097 (DEB), 098 (RPM) a 104 (mazání z archivů) jsou
**Neimplementovat**. RAR (096) je jen čtení a extrakce, nikoli tvorba.
Poznámka k auditu 2026-12-19: v `crates/archive` existoval rozpracovaný
prototyp (naivní TAR/ZIP extrakce, stub `archive_walk`, neúplné vytváření
TARu, nebezpečné či chybějící kontroly, žádné testy). E5-T01 byl 2026-12-20
nahrazen bezpečným read-only čtením a detekcí formátu, E5-T02 bezpečnou
extrakcí; prototyp tvorby zbývá dokončit v E5-T03.

### E5-T01 — Bezpečné čtení archivů a detekce formátu

- Funkce: 090–093, 095, 096, 107.
- Cíl: read-only procházení ZIP, TAR, TAR.GZ, TAR.XZ, 7z a RAR (7z/RAR přes
  ověřené externí programy), detekce formátu podle obsahu a bezpečný model
  položek archivu (bez traversal, absolutních cest a sledování nebezpečných
  symlinků).
- Závislosti: E4-T01 (společné průchody/metadata), schválené závislosti.
- Soubory: `crates/archive/src/{lib,error,walk,extract,zip}.rs`,
  `crates/archive/Cargo.toml`, `tests/fixtures/`.
- Akceptace:
  - `archive_walk` skutečně navštíví všechny položky deterministicky a
    nevrátí falešný kořen; `WalkControl::Stop` traversal zastaví;
  - detekce podle magic bytes funguje bez ohledu na příponu (ZIP, TAR,
    gzip/xz obal TARu, 7z, RAR) a neznámý obsah je srozumitelná chyba;
  - `../`, absolutní cesty, nebezpečné symlinky a překročení limitů
    (počet položek, celková dekomprimovaná data, velikost archivu) jsou
    odmítnuty před zápisem;
  - chybějící `7z`/`unrar` je srozumitelná chyba, nikoli pád; ověření
    dostupnosti nevolá program s neplatnými argumenty;
  - testy s fixture archivy všech podporovaných formátů pokryjí validní
    obsah, prázdný archiv, traversal `../../escape`, symlinky, limity a
    chybějící programy.
- Stav: **DONE** (2026-12-20). Implementováno v `crates/archive/src/walk.rs`
  (+ úklid `error.rs`, `extract.rs`, `zip.rs`, `create.rs`, `lib.rs`),
  fixture archivy v `tests/fixtures/archives/`; 6 unit + 8 integračních
  testů v `rcommander-archive` prošlo. ADR-037.

### E5-T02 — Bezpečná extrakce vybraných položek

- Funkce: 102, 105 (spolupráce s testem integrity), 090–096.
- Cíl: extrahovat vybrané soubory/adresáře do cílového adresáře s ochranou
  proti path traversal, symlinkům, přepisu existujících dat a expanzním
  bombám; chyby nést s přesnou cestou.
- Závislosti: E5-T01.
- Soubory: `crates/archive/src/{extract,zip,error}.rs`, testy.
- Akceptace:
  - extrakce respektuje limity `max_total_bytes`, `max_items` a velikost
    archivu ještě před zápisem nebo průběžně bez překročení limitu;
  - dočasný cíl v cílové složce + bezpečné dokončení chrání existující
    soubory; při chybě nezůstanou částečná data bez vysvětlení;
  - skryté soubory se řídí `include_hidden`, symlinky se vytvoří jen po
    bezpečném ověření cíle, jinak se odmítnou;
  - testy pokryjí ZIP/TAR/TAR.GZ/TAR.XZ/7z/RAR extrakci, `../../escape`,
    absolutní cesty, hluboké cesty, limity, prázdné adresáře, existující cíl
    a režim jen pro čtení (198) na úrovni backendu.
- Stav: **DONE** (2026-12-20). Implementováno v `crates/archive/src/extract.rs`
  (jednotný bezpečný pipeline, dočasný soubor + atomické dokončení, limity,
  výběr položek, skryté položky, symlinky, read-only) a `zip.rs` (delegace);
  `error.rs` doplněn o `AlreadyExists`, `UnsafeTargetPath` a `ReadOnly`.
  9 unit + 8 integračních testů čtení + 14 integračních testů extrakce
  v `rcommander-archive` prošlo. ADR-038.

### E5-T03 — Vytváření ZIP, TAR.GZ a 7z

- Funkce: 099, 100, 101, 106 (heslo, pokud formát/backend podporuje).
- Cíl: vytvořit nové archivy podporovaných formátů bez přepisu existujícího
  archivu bez potvrzení a s volbou komprese.
- Závislosti: E5-T01.
- Soubory: `crates/archive/src/{create,error}.rs`, testy/fixtures.
- Akceptace:
  - vytvoření TAR.GZ i ZIP probíhá nativně a 7z přes ověřený externí
    program s programem + argumenty bez shellu;
  - existující cílový archiv se nepřepíše před úspěšným vytvořením
    dočasného souboru; chyba zachová původní data a uklidí dočasná data;
  - symlinky se zachovají podle options, prázdné adresáře se neztratí;
  - vytvoření RARu není dostupné (096 jen čtení/extrakce);
  - testy ověří kulatý výlet vytvoření → přečtení, existující cíl, chybu
    zápisu, prázdný adresář, neplatný formát a chybějící `7z`.
- Stav: **DONE** (2026-12-20). `create.rs` nahrazuje prototyp: nativní TAR,
  TAR.GZ a ZIP (AES-256 heslo), 7z přes `7z a -snl -spd` s vyloučením
  přeskočených symlinků (`-x!`) a `-mhe=on` při hesle, vždy bez shellu.
  Dočasný soubor/adresář v cílové složce (`temp.rs`) + atomická instalace
  bez přepisu (`hard_link`) nebo s `overwrite` (`rename`); chyba uklidí
  dočasná data a ponechá původní archiv. Symlinky se zachovají podle
  `preserve_symlinks` (nebezpečné se odmítnou), prázdné adresáře zůstávají,
  RAR vytvořit nelze. 8 integračních testů v `tests/create_archives.rs`
  a 3 unit testy (chybějící/selhávající 7z, redakce hesla v Debug). ADR-039.

### E5-T04 — Přidání do archivu bezpečným přebalením

- Funkce: 103.
- Cíl: přidat položky do podporovaného zapisovatelného archivu bezpečným
  přebalením (nový dočasný archiv, ověření, atomická náhrada).
- Závislosti: E5-T01, E5-T02, E5-T03.
- Soubory: `crates/archive/src/{create,extract,lib}.rs`, testy.
- Akceptace:
  - přidání nikdy neupravuje existující archiv přímo; nejprve vznikne
    nový archiv a po ověření se bezpečně instaluje;
  - kolize jména vyžaduje potvrzení nebo je odmítnuta podle options;
  - při chybě zůstane původní archiv beze změny;
  - testy pokryjí přidání souboru/adresáře, kolizi, přerušení/chybu při
    přebalení, zachování původních položek a nepodporovaný formát.
- Stav: **DONE** (2026-12-20). `add_to_archive` v `create.rs` rozpozná
  zapisovatelný formát (TAR, TAR.GZ, ZIP, 7z; TAR.XZ a RAR odmítne jako
  read-only), extrahuje původní archiv do dočasné staging složky v cílovém
  adresáři se zapnutými limity, sloučí nové soubory/adresáře/symlinky
  (kolize bez `replace_existing` je `EntryCollision`, s ním bezpečná
  náhrada; sloučení existujících adresářů je povoleno), vytvoří nový archiv,
  ověří jeho formát a položky, obnoví oprávnění původního archivu a teprve
  potom ho atomicky nahradí `rename`. `AddOptions`/`AddReport` a
  `ArchiveError::EntryCollision` jsou exportované. Přidáno 5 integračních
  testů v `tests/add_archives.rs` (všechny zapisovatelné formáty, symlinky,
  kolize/sloučení adresářů, chyba při přebalení, read-only, neplatné volby,
  TAR.XZ/RAR/neznámý obsah). ADR-040.

### E5-T05 — Test integrity a heslem chráněné archivy

- Funkce: 105, 106.
- Cíl: ověřit integritu archivů všech podporovaných formátů a otevřít
  heslem chráněné archivy, pokud to formát/backend podporuje.
- Závislosti: E5-T01, E5-T02.
- Soubory: `crates/archive/src/{zip,extract,error,integrity,lib}.rs`,
  `docs/security.md`.
- Akceptace:
  - test integrity vrací jasný výsledek pro platný i poškozený archiv a
    nepředstírá úspěch při chybě externího programu;
  - heslo se předává bezpečně (program + argumenty, nikdy log/TOML), špatné
    heslo je srozumitelná chyba a jiné chování než u nešifrovaného archivu;
  - testy pokryjí poškozený archiv, špatné heslo, správné heslo u
    podporovaných formátů (ZIP/7z/RAR, pokud je backend umí), chybějící
    nástroj a nepřítomnost hesla v logu.
- Stav: **DONE** (2026-12-21). `crates/archive/src/integrity.rs` přidává
  `test_archive_integrity`, `IntegrityOptions` a `IntegrityReport` pro všech
  šest formátů: nativní TAR/TAR.GZ/TAR.XZ/ZIP se čtou celé do konce
  (gzip/xz/ZIP CRC a AES autentizace), 7z/RAR se ověřují přes
  `7z t`/`unrar t` (program + argumenty bez shellu, nenulový exit je vždy
  `IntegrityFailed`, chybějící nástroj `ExternalProgramNotFound`). Přidány
  `ArchiveError::PasswordRequired`, `InvalidPassword`, `IntegrityFailed`,
  `archive_entries_with_password`/`archive_walk_with_password`, `password`
  v `ExtractionOptions`/`AddOptions` a přebalení šifrovaných archivů se
  stejným heslem; heslo je v `Debug` vždy `<redacted>` a výstup externích
  nástrojů se před chybou rediguje. Opravena přechodná ETXTBSY chyba
  spouštění testovacích skriptů (`spawn_with_retry`). 3 integrity + 1 walk
  + 1 extract unit testů a 4 integrační testy v
  `tests/integrity_passwords.rs` (platné/prázdné/zkrácené/poškozené archivy
  všech formátů, ZIP/7z bez/špatné/správné heslo pro listování, extrakci,
  integritu a přebalení, redakce hesla, limity, traversal, chybějící
  nástroj). Dokumentace `docs/security.md`. ADR-041.

### E5-T06 — TUI integrace archivů

- Funkce: 090–093, 095–096, 099–103, 105–107.
- Cíl: z TUI procházet archiv Enterem, zobrazit obsah ve virtuálním panelu,
  extrahovat vybrané položky a vytvořit/testovat archiv přes explicitní akce
  a paletu, bez interního prohlížeče a bez blokování UI.
- Závislosti: E5-T01 až E5-T05.
- Soubory: `crates/tui/src/{app,panel,input,ui,lib,archive_panel,archive_worker}.rs`,
  `crates/config/src/{keymap,model}.rs`, `config.example.toml`.
- Akceptace:
  - Enter na archiv otevře jeho obsah, navigace funguje bezpečně, Esc vrací
    do původního panelu a značky/filtr se neztratí;
  - extrakce vybraných položek je dostupná z palety, na pozadí (worker +
    kanál) a chyby zobrazí přesnou cestu;
  - tvorba archivu, přidání a test integrity jsou dostupné z palety; read-only
    režim blokuje zápisy srozumitelnou chybou;
  - testy přes `TestBackend` pokryjí vstoupení do archivu, navigaci, extrakci,
    chybový stav, klávesové mapování a malý terminál.
- Stav: **DONE** (2026-12-21). `crates/tui/src/archive_panel.rs` přidává
  read-only `ArchivePanel` nad validovanými položkami (prefix, adresáře,
  kurzor, značky podle relativní cesty, extrakční výběr); `archive_worker.rs`
  spouští extrakci, tvorbu, přidání a test integrity v pracovním vlákně
  s výsledkem přes `mpsc` kanál a neblokujícím `try_recv` v event loopu.
  `Enter` na archiv (včetně detekce magic bytes, 107) otevře panel, navigace
  je bezpečná a `Esc` vrací do původního panelu bez změny značek, kurzoru a
  filtru. Do keymapy a palety přibyly `ExtractArchive` (`Ctrl+Shift+E`),
  `CreateArchive` (`Ctrl+Shift+A`), `AddToArchive` (`Alt+Shift+A`) a
  `TestArchive` (`Alt+Shift+T`); `general.read_only` a `ShellOptions::read_only`
  blokují zápisy archivů srozumitelným oznámením (čtení a integrita zůstávají
  povolené). Testy: 4 unit `archive_panel`, 4 `archive_worker`, 4 TestBackend
  scénáře v `ui.rs` (vstup/navigace/Esc, extrakce z palety přes kanál, chyba
  s přesnou cestou + malý terminál, klávesové mapování + neplatný archiv) a
  2 akceptační testy v `crates/tui/tests/acceptance.rs` (tvorba/přidání/
  integrita, read-only blokace). ADR-042.

### E5-T07 — Akceptační scénáře, fixtures, dokumentace a regrese

- Funkce: 090–093, 095–096, 099–103, 105–107.
- Cíl: vytvořit malé deterministické fixture archivy a ověřit scénáře
  z `SPEC.md` §7 (ZIP/TAR/TAR.GZ/TAR.XZ/7z/RAR, traversal, extrakce).
- Závislosti: E5-T01 až E5-T06.
- Soubory: `tests/fixtures/` (README + archivy), `docs/{architecture,
  decisions,security}.md`, `README.md`, `TASKS.md`, `PROGRESS.md`.
- Akceptace:
  - fixture archivy jsou malé, deterministické a dokumentované; žádná
    reálná uživatelská data;
  - scénář `../../escape` a další bezpečnostní testy projdou pro všechny
    podporované formáty;
  - dokumentace popíše formáty, limity, hesla, read-only chování a chybějící
    externí nástroje;
  - `cargo fmt --all -- --check`, `cargo check --workspace --all-targets`,
    `cargo clippy --workspace --all-targets -- -D warnings`,
    `cargo test --workspace` a `cargo build --release` projdou.
- Stav: **DONE** (2026-12-21). Přidán `tests/fixtures/archives/README.md`
  s přehledem všech 29 deterministických fixture, formátů, výjimky
  `absolute.7z` (7z nedovolí absolutní cestu), regenerací a bezpečnostními
  scénáři. Scénáře `../../escape`, absolutní cesty a escapující symlinky
  pokrývají všechny podporované formáty v `read_archives.rs` a
  `extract_archives.rs` (včetně ověření, že cíl před odmítnutím nevznikne).
  Aktualizována dokumentace `docs/architecture.md` (Etapa 5, TUI moduly),
  `docs/keybindings.md` (archivní akce a virtuální panel archivu),
  `docs/security.md` (TUI/read-only), `docs/decisions.md` (ADR-042),
  `README.md` a `config.example.toml`. Všechny povinné kontroly prošly
  (773 testů, 0 selhalo; release build bez varování).

## Etapa 6 — Vzdálené systémy (DONE)

Funkční rozsah: 108–110, 112–113, 120–124, 128–129 (`SPEC.md` §3.6 a §8).
Funkce 111 (SCP), 114–119 jsou **Neimplementovat**. Fronta přenosů 125–126
a pauza/pokračování patří do etapy 7. Hesla nikdy do TOML, logů ani
repozitáře; TLS certifikáty a SSH host keys se ověřují.

**Uzavření (2026-12-24):** E6-T01 až E6-T08 jsou hotové a otestované; E6-T08
napojil profily, připojení a přenosy na pozadí do běžící aplikace/TUI, takže
dřívější výhrada auditu 2026-12-23 je vyřešená. Volitelné live testy SFTP
(klíč/agent), SMB a skutečný keyring roundtrip v tomto prostředí neběžely
(`sshd`, `smbd`/`smbpasswd` ani izolovaná Secret Service nejsou dostupné);
offline akceptace a všechny povinné kontroly prošly. To je omezení prostředí
pro volitelné `#[ignore]` testy, nikoli nehotový úkol.

### E6-T01 — FTP a FTPS backend

- Funkce: 108, 109.
- Cíl: implementovat read/write adaptéry FTP a FTPS s deklarovanými
  schopnostmi a bezpečnou autentizací.
- Závislosti: schválené síťové závislosti, E2-T01 (backend kontrakt).
- Soubory: `crates/fs-remote/src/{lib,ftp,...}.rs`, `crates/fs-remote/Cargo.toml`.
- Akceptace:
  - FTP i FTPS umí alespoň `list/stat/read/write/create_dir/rename/remove`
    podle skutečných schopností; nepodporované operace vrátí srozumitelný
    důvod místo tichého obejití;
  - FTPS ověřuje TLS certifikát, nepřijímá neznámý certifikát potichu;
  - přihlašovací údaje se nikdy nezapíšou do logu ani TOML;
  - offline unit testy + volitelné integrační testy proti izolovanému
    lokálnímu FTP/FTPS serveru (oddělené od rychlých testů).
- Stav: **DONE** (2026-12-21). `crates/fs-remote/src/ftp.rs` implementuje
  `FtpBackend` pro plain FTP i explicitní FTPS (`suppaftp` s `rustls`
  a `no-log`), ověření certifikátu přes rustls bez možnosti vypnutí,
  redigované `FtpCredentials`/`FtpConfig` bez `Serialize`, validaci
  absolutních UTF-8 cest a názvů, MLSD s fallbackem na `LIST`, bezpečný
  zápis přes dočasný soubor + `SIZE` + `RNFR`/`RNTO` (včetně zálohy
  původního cíle), rekurzivní kopii a mazání, poctivé `Capabilities`
  a typované mapování chyb (`Connection`/`Authentication`/`Verification`/
  `Remote`). Rozšířeno `FileBackend` o `read_file`/`write_file` (lokální
  backend přes dočasný soubor) a `CoreError` o vzdálené varianty. Přidán
  vestavěný loopback FTP/FTPS server pro offline testy (původně 13 FTP/FTPS
  testů; E6-T07 přidal 2 akceptační testy scénáře 6, celkem 15 FTP/FTPS a 19
  s 4 společnými testy `common`) a volitelné `#[ignore]` integrační
  testy v `tests/ftp_integration.rs`. Aktualizována dokumentace
  `docs/architecture.md`, `docs/security.md`, `docs/decisions.md`
  (ADR-043) a `README.md`. Všechny povinné kontroly prošly (795 testů,
  0 selhalo; release build bez varování).

### E6-T02 — SFTP backend, SSH klíče a agent

- Funkce: 110, 112, 121, 122.
- Cíl: SFTP připojení přes SSH klíče nebo SSH agent s ověřením host key;
  nejde o samostatný terminálový SSH klient.
- Závislosti: E6-T01 (společný remote základ), schválené závislosti.
- Soubory: `crates/fs-remote/src/{common,sftp,sftp/tests}.rs`,
  `crates/fs-remote/tests/sftp_integration.rs`, `docs/security.md`.
- Akceptace:
  - SFTP umí deklarované operace a správně mapuje chyby na typované chyby;
  - SSH klíč i agent fungují bez ukládání hesel do TOML; neznámý host key
    se nepřijme potichu a lze ho ověřit proti známým klíčům;
  - heslo či token se neobjeví v logu; chybějící klíč/agent je srozumitelná
    chyba;
  - offline testy + volitelné integrační testy proti izolovanému lokálnímu
    `sshd` (dočasný konfigurační adresář, klíče jen pro test).
- Stav: **DONE** (2026-12-22) — `crates/fs-remote/src/sftp.rs` (`russh`
  0.63 + `russh-sftp` 4.0, ověření host key proti `known_hosts` s odmítnutím
  neznámého/změněného klíče, klíč i ssh-agent, poctivé schopnosti, bezpečný
  zápis/kopie, typované chyby); 26 offline unit testů v `sftp/tests.rs` +
  2 `#[ignore]` integrační testy v `tests/sftp_integration.rs` (klíčovým
  souborem a přes ssh-agent; E6-T07 je rozdělil, neběžely, `sshd` v prostředí
  chybí). ADR-044.

### E6-T03 — SMB/Samba backend

- Funkce: 113.
- Cíl: implementovat SMB backend s poctivými schopnostmi a bezpečným
  ověřováním přihlášení.
- Závislosti: E6-T01 (společný remote základ), schválené závislosti.
- Soubory: `crates/fs-remote/src/{smb,...}.rs`, `crates/fs-remote/Cargo.toml`.
- Akceptace:
  - `list/stat/read/write/create_dir/rename/remove` podle schopností SMB;
    atomický rename, chmod, symlinky ani resume se nepředpokládají;
  - citlivé údaje se neukládají do TOML ani logu;
  - offline testy + volitelné integrační testy proti izolovanému lokálnímu
    Samba serveru (žádný reálný server).
- Stav: **DONE** (2026-12-22) — `crates/fs-remote/src/smb.rs`
  (`smb2` 0.44.0, čistě Rust SMB 2/3, NTLM, podepisování, volitelné
  šifrování, vlastní Tokio runtime; jen pojmenované účty, odmítnutí
  host/anonymní session a nepodepsaných odpovědí, bez DFS a auto-reconnectu;
  `SmbCredentials`/`SmbConfig` bez `Serialize` s redigovaným `Debug`;
  poctivé schopnosti, bezpečný zápis přes dočasný soubor, rekurzivní
  kopie/přesun/mazání bez následování odkazů, typované chyby); 37 offline
  unit testů v `smb/tests.rs` (in-memory fake interního `SmbOps` seamu) +
  1 `#[ignore]` integrační test v `tests/smb_integration.rs` proti
  izolovanému lokálnímu Samba serveru (`RCOMMANDER_SMB_TEST_*`; neběžel,
  `smbd`/`smbclient`/`smbpasswd` v prostředí chybí). ADR-045.

### E6-T04 — Uložené profily připojení a klíčenka

- Funkce: 120, 123.
- Cíl: bezpečně ukládat a načítat profily připojení; hesla jen přes
  systémovou klíčenku, nikdy v plaintextu.
- Závislosti: E6-T01, E6-T02, E6-T03.
- Soubory: `crates/config/src/{model,load}.rs`, `crates/fs-remote/src/...`,
  `config.example.toml`, `docs/security.md`.
- Akceptace:
  - profily v TOML neobsahují hesla ani tokeny; validace odmítne citlivé
    klíče a chybná spojení s názvem pole;
  - načtení/uložení hesla jde přes systémovou klíčenku (Secret Service),
    chybějící služba je srozumitelná chyba, ne pád ani plaintext fallback;
  - logy neobsahují tajné údaje;
  - testy s izolovanou/dočasnou/budovanou klíčenkou a fake klientem pokryjí
    validaci profilů, chybějící službu a absenci tajných údajů v TOML/logu.
- Stav: **DONE** (2026-12-22) — schéma `[connections] profiles` a validace
  v `crates/config/src/model.rs` (čtyři typy profilů, přesné cesty polí,
  rekurzivní odmítnutí citlivých klíčů bez opakování hodnoty), atomické
  ukládání konfigurace s mode `0600` v `crates/config/src/load.rs`,
  `SecretStore`/`SystemKeyring` nad `keyring` 3.6.3 (Secret Service,
  `rcommander`, bez plaintextového fallbacku) v `crates/fs-remote/src/keyring.rs`,
  `resolve_profile`/`connect_profile` s redakcí `Debug` v `profile.rs`;
  ADR-046, `config.example.toml`, `docs/security.md`. Testy: config roundtrip
  a validace, fake `SecretStore`, chybějící služba a skutečný `SystemKeyring`
  s izolovanou neplatnou D-Bus adresou (`tests/keyring_integration.rs`,
  skutečný roundtrip `#[ignore]` za `RCOMMANDER_KEYRING_TEST=1`).

### E6-T05 — Přenos mezi servery

- Funkce: 124.
- Cíl: přenášet mezi dvěma vzdálenými backendy bezpečným streamem nebo
  přes bezpečný dočasný soubor; zdroj smazat teprve po ověření cíle.
- Závislosti: E6-T01 až E6-T04, E2-T07 (vzor ověření před odstraněním).
- Soubory: `crates/fs-remote/src/transfer.rs`, `crates/core/src/operation.rs`.
- Akceptace:
  - přenos mezi backendy nejprve ověří dokončenou kopii (velikost/obsah),
    teprve pak odstraní zdroj; selhání zdroj zachová;
  - dočasná data se uklidí, původní cíl se při chybě nepoškodí;
  - testy s izolovanými servery nebo fake backendy pokryjí úspěch, chybu
    uprostřed, kolizi a rozdílné schopnosti backendů.
- Stav: **DONE** (2026-12-22) — `crates/fs-remote/src/transfer.rs`:
  generický `transfer_entry` над `FileBackend` (libovolná kombinace
  backendů), který zdroj nejdřív přepíše do jedinečného dočasného jména
  v cílové složce, ověří typ/velikost/obsah celého stromu včetně symlinků,
  existující cíl při `replace = false` odmítne před zápisem, při
  potvrzené náhradě původní cíl odloží stranou, nainstaluje ověřenou kopii,
  znovu ověří cílovou cestu a teprve pak uklidí zálohu a (v režimu přesunu)
  odstraní zdroj; selhání uklidí dočasná data a zachová zdroj i původní cíl.
  Před zápisem proběhne preflight proti schopnostem cíle (např. symlinky bez
  `capabilities().symlink` jsou odmítnuty bez zápisu). 10 offline testů
  s in-memory fake backendy (kopie souboru, přesun stromu se symlinky,
  kolize bez náhrady, chyba uprostřed stromu, poškozená kopie, potvrzená
  náhrada, rozdílné schopnosti, selhání rename při instalaci s obnovou cíle,
  selhání smazání zdroje, přenos na sebe). E6-T06 přidal 3 testy průběhu
  a zrušení (celkem 13). E6-T07 přidal 2 offline akceptační testy scénáře 6
  proti dvěma loopback FTP/FTPS serverům (oba směry, zrušení před instalací
  a selhání `STOR` se zachováním původního cíle; viz E6-T07 a E6-T01).
  ADR-047.

### E6-T06 — Průběh a přenosy na pozadí

- Funkce: 128, 129.
- Cíl: zobrazovat průběh přenosu a spouštět přenosy na pozadí bez blokování
  render smyčky TUI (fronta jako celek patří do etapy 7).
- Závislosti: E6-T01 až E6-T05.
- Soubory: `crates/tui/src/{app,lib,ui}.rs`, `crates/fs-remote/src/...`.
- Akceptace:
  - průběh nese celkový i přenesený objem a chybový stav; UI zůstává
    responzivní (ověřeno kanálem a testem stavu);
  - přerušení/chyba nepoškodí původní cílový soubor;
  - testy pokryjí průběh, chybový stav, souběh s ovládáním UI a úklid dat.
- Stav: **DONE** (2026-12-24; původní částečná implementace doplněna
  produkčním napojením v E6-T08) —
  `crates/fs-remote/src/transfer.rs` rozšířen o
  `transfer_entry_with_progress`, `TransferProgress` (fáze, celkový a
  přenesený počet souborů/bajtů) a kooperativní zrušení přes chybu callbacku;
  zrušení uklidí staging a zachová zdroj i původní cíl.
  `crates/tui/src/transfer_worker.rs` spouští přenos v samostatném vlákně,
  posílá `Progress`/`Finished` (`Completed`/`Cancelled`/`Failed`) přes kanál
  a nabízí `cancel()`; `App` drží `TransferDisplay` (stav, průběh, chyba),
  event loop helpery worker startují a neblokujícím `try_recv` odebírají
  aktualizace a `ui.rs` kreslí průběh a chybový stav do stavového řádku.
  Testy: 3 nové fs-remote testy průběhu a zrušení (13 transfer celkem),
  2 worker testy (pozadí, zrušení se zachováním cíle a zdroje, UI reaguje
  na vstup při blokovaném přenosu), 1 test přes event-loop helpery a 1 render
  test průběhu/chyby. ADR-048. Produkční volající `App::request_transfer`
  (`run_pending_copy_to_other` a `run_pending_move` pro přenosy mezi různými
  backendy), akce `CopyToOtherPanel`/`CancelTransfer` a vykreslení stavu
  doplnil E6-T08; akceptace „spouštět přenosy na pozadí“ je splněna
  v běžící aplikaci (ověřeno offline testy E6-T08).

### E6-T07 — Akceptační scénáře, dokumentace a regrese etapy 6

- Funkce: 108–110, 112–113, 120–124, 128–129.
- Cíl: ověřit scénář 6 z `SPEC.md` §7 (FTP/FTPS, SFTP klíčem i agentem,
  SMB; přenos oběma směry; přerušení nepoškodí cíl) a dokumentovat limity.
- Závislosti: E6-T01 až E6-T06.
- Soubory: `docs/{architecture,security,decisions}.md`, `README.md`,
  `tests/fixtures/README.md`, `TASKS.md`, `PROGRESS.md`.
- Akceptace:
  - dokumentace popíše profily, klíčenku, ověřování certifikátů/host keys,
    schopnosti backendů a jak spouštět volitelné síťové integrační testy;
  - žádné reálné servery ani tajné údaje v repozitáři;
  - všechny povinné offline kontroly projdou; síťové testy jsou oddělené
    a popsané (včetně podmínek prostředí, pokud nejsou dostupné).
- Stav: **DONE** (2026-12-23) — scénář 6 je offline ověřen dvěma novými
  testy `scenario_6_plain_ftp_transfers_both_ways_and_preserves_target_on_interruption`
  a `scenario_6_ftps_transfers_both_ways_and_preserves_target_on_interruption`
  v `crates/fs-remote/src/ftp/tests.rs` (dvě loopback instance, přenos oběma
  směry, kooperativní zrušení před instalací a simulované selhání `STOR`;
  původní cílový soubor zůstane beze změny a nezůstanou dočasná data).
  `crates/fs-remote/tests/sftp_integration.rs` je rozdělený na klíčový
  a ssh-agentový `#[ignore]` roundtrip (oba směry, kolize bez replace
  zachová cíl); FTP/FTPS, SFTP, SMB a keyring volitelné testy jsou oddělené
  a dokumentované včetně příkazů a proměnných prostředí. `docs/security.md`
  obsahuje matici ověření scénáře 6, stav prostředí a známá omezení;
  `docs/architecture.md` tabulku schopností backendů; `README.md` a
  `tests/fixtures/README.md` byly aktualizované. Žádné reálné servery,
  klíče ani tajné údaje v repozitáři nejsou. Offline kontroly prošly
  (898 testů, 0 selhalo, 7 ignorovaných: 2 FTP, 2 SFTP, 1 SMB, 2 klíčenka);
  `sshd`, `smbd`/`smbclient`/`smbpasswd` a izolovaná Secret Service v
  prostředí chybí, takže live SFTP/SMB/keyring testy neběžely. Známá
  omezení: chybějící uživatelské napojení vzdálených připojení, profilů
  a přenosů na pozadí do TUI/aplikace (v době E6-T07; doplněno v E6-T08),
  jen explicitní FTPS, průběh po souborech a fronta/resume až v etapě 7.
  ADR-049, upřesněno ADR-050 a ADR-051.

### E6-T08 — Napojení vzdálených připojení, profilů a přenosů do aplikace/TUI

- Funkce: 108–110, 113, 120–124, 128–129.
- Cíl: zpřístupnit vzdálené backendy, uložené profily a přenosy na pozadí
  v běžící aplikaci: výběr/připojení profilu, otevření vzdálené cesty
  v panelu a spuštění přenosu mezi lokálním a vzdáleným nebo dvěma vzdálenými
  backendy s průběhem, chybovým stavem a zrušením, bez blokování UI.
- Závislosti: E6-T01 až E6-T06.
- Soubory: `crates/app/src/main.rs`, `crates/app/Cargo.toml`,
  `crates/tui/src/{app,lib,input,ui,...}.rs`,
  `crates/config/src/{keymap,model}.rs`,
  `docs/{architecture,security,keybindings,decisions}.md`, `README.md`.
- Akceptace:
  - aplikace načte `[connections] profiles`, vytvoří backend přes
    `resolve_profile`/`connect_profile`/`SystemKeyring` a tajné údaje se
    nikdy neobjeví v TOML, logu ani chybách;
  - uživatel může z TUI (akce + příkazová paleta, bez F1–F10) zvolit profil,
    otevřít jeho cestu v panelu a operace nad backendem respektují
    `Capabilities` (nepodporované operace vrátí srozumitelný důvod);
  - kopie/přesun mezi lokálním a vzdáleným backendem nebo dvěma vzdálenými
    backendy používají `transfer_entry_with_progress` v pracovním vlákně,
    zobrazují průběh/chybu a umožňují zrušení; `App::request_transfer` má
    produkčního volajícího, ne jen test;
  - testy (fake/loopback, bez reálných serverů) pokryjí načtení a připojení
    profilu, spuštění transferu z akce/palety, průběh, chybu, zrušení a
    responzivitu UI; chybějící klíčenka/síť nespadne;
  - dokumentace a klávesy jsou aktualizované, povinné kontroly projdou.
- Stav: **DONE** (2026-12-24). `crates/app/src/main.rs` předává načtenou
  konfiguraci včetně `[connections] profiles` do TUI; produkční `run` používá
  `SystemProfileConnector` (`connect_profile` + `SystemKeyring`). TUI drží
  `PanelBackends` s lokálním backendem a připojenými vzdálenými backendy,
  `ShowConnections` (`Alt+K`) otevře dialog uložených profilů, připojení
  probíhá v pracovním vlákně a úspěch přepne aktivní panel na vzdálenou cestu
  `/` (chyba ponechá lokální panel a bezpečné oznámení). `CopyToOtherPanel`
  (`Alt+Shift+D`) a přesun `Move` mezi různými backendy spouštějí
  `transfer_entry_with_progress` přes `TransferTask`/transfer worker
  s průběhem, chybou a zrušením (`CancelTransfer`, `Alt+Shift+X`); přenos na
  sebe, existující cíl bez potvrzení a chyby zachovají zdroj i původní cíl.
  Vzdálené panely odmítají lokální otevření/editor/spuštění/náhled/hledání/
  archivy a operace respektují `Capabilities` (`Unsupported` s důvodem).
  Testy: 8 nových TUI testů (výběr a asynchronní připojení profilu včetně
  navigace, chyba připojení bez pádu, omezení a schopnosti vzdáleného panelu,
  kopie z palety přes worker, zrušení se zachováním zdroje a responzivitou,
  přesun mezi backendy včetně selhání, přenos mezi dvěma profily, vykreslení
  dialogu a označení panelu) a 1 app integrační test načtení profilů bez
  citlivých údajů. ADR-051.

## Etapa 7 — Fronty a synchronizace (DONE)

Funkční rozsah: 047, 125–126, 184–190, 197–198 (`SPEC.md` §3.2, §3.6,
§3.9, §3.10 a §8). Funkce 191 (obousměrná synchronizace) je
**Neimplementovat**.

### E7-T01 — Model fronty operací a stavy

- Funkce: 184.
- Cíl: implementovat frontu operací se stavy `Queued -> Running -> Completed`
  / `Failed` / `Cancelled` a `Paused -> Running`, bez blokování UI.
- Závislosti: E6-T06.
- Soubory: `crates/core/src/{operation,queue,...}.rs`,
  `crates/tui/src/{app,lib,ui}.rs`.
- Akceptace:
  - přechody stavů jsou typované a testované včetně chyb, zrušení a pauzy;
  - fronta běží mimo render smyčku a výsledky doručuje kanálem;
  - testy pokryjí pořadí, souběh, zrušení, chybový stav a responzivitu UI.
- Stav: **DONE** (2026-12-24). `crates/core/src/queue.rs` zavádí typované
  `OperationState`/`OperationRecord::transition_to` s `TransitionError`,
  `OperationQueue` s manažerským vláknem, pracovními vlákny a kanálem
  (`StateChanged`/`Progress`/`Finished`), kooperativní pauzu/cancel přes
  `JobContext::checkpoint` a omezenou souběžnost. TUI přenosy jsou napojené
  na `TransferQueue`, `App` drží frontu požadavků a stavy všech položek;
  testy pokrývají přechody, pořadí, souběh, chybu, pauzu/resume, zrušení,
  pořadí více přenosů a responzivitu UI. ADR-052.

### E7-T02 — Pozastavení a pokračování přenosu

- Funkce: 125, 126, 185, 186.
- Cíl: fronta přenosů, pozastavení a pokračování, pokud to backend bezpečně
  podporuje; jinak srozumitelný důvod.
- Závislosti: E7-T01, E6-T01 až E6-T05.
- Soubory: `crates/fs-remote/src/...`, `crates/core/src/queue...`.
- Akceptace:
  - pauza zastaví další data bez poškození cíle; pokračování naváže jen
    tam, kde to backend bezpečně umí;
  - nepodporovaný resume se nesimuluje a neztratí data;
  - testy pokryjí pauzu, pokračování, nepodporovaný backend, chybu uprostřed
    a zachování původního cíle.
- Stav: **DONE** (2026-12-24). `crates/config` přidává akce
  `PauseTransfer` (`Alt+Shift+S`) a `ResumeTransfer` (`Alt+Shift+R`) včetně
  validace a ukázkové konfigurace; `App` a event loop je předávají frontě
  jako kooperativní pauzu/resume bez blokování render smyčky. Worker
  kontroluje checkpoint v každém progress callbacku, takže pauza zastaví
  čtení dalších souborů a ponechá staging izolovaný od původního cíle; chyba
  uprostřed přenosu staging uklidí a zachová zdroj i původní cíl.
  `rcommander_fs_remote::ensure_resume_supported` ověří `Capabilities::resume`
  obou backendů pro obnovení přerušeného přenosu a jinak vrátí
  `Unsupported` s důvodem bez změny dat; vestavěné backendy poctivě hlásí
  `resume = false`. Testy pokrývají pauzu, pokračování, nepodporovaný
  backend, chybu uprostřed, zachování zdroje a původního cíle, validní
  stavy/oznámení a dostupnost akcí v paletě. ADR-053.

### E7-T03 — Paralelní kopírování s omezenou souběžností

- Funkce: 187.
- Cíl: souběžné operace řízené `transfers.concurrency` s izolací chyb
  a bezpečným zápisem každého cíle.
- Závislosti: E7-T01.
- Soubory: `crates/core/src/operation.rs`, `crates/fs-local/src/copy.rs`,
  `crates/tui/src/...`, `config.example.toml`.
- Akceptace:
  - počet současně běžících operací nikdy nepřekročí platný limit;
  - chyba jedné operace nepoškodí ostatní ani zdroj;
  - testy pokryjí limit, souběh, chybu jedné položky a úklid dočasných dat.
- Stav: **DONE** (2026-12-25). `App::transfer_concurrency` bere
  validovaný `transfers.concurrency` (minimálně 1) a event loop vytváří
  `TransferQueue::with_concurrency` právě s tímto limitem; manažerské vlákno
  `OperationQueue` drží počet současně běžících přenosů pod limitem a chyba
  jednoho úkolu je izolovaná. Testy pokrývají dodržení limitu 2 (třetí přenos
  čeká na volný slot), souběh, izolaci chyby jednoho přenosu bez poškození
  ostatních cílů ani zdrojů a úklid `.rcommander-transfer-*` dočasných dat;
  ukázková konfigurace dokumentuje rozsah 1–16.

### E7-T04 — Ověření integrity po kopírování

- Funkce: 188.
- Cíl: interní ověření dokončené kopie (bez samostatného nástroje SHA-256,
  funkce 048 je **Neimplementovat**) před náhradou cíle/odstraněním zdroje.
- Závislosti: E7-T03.
- Soubory: `crates/fs-local/src/copy.rs`, `crates/core/src/operation.rs`.
- Akceptace:
  - ověření kontroluje strukturu, typy, velikosti a obsah podle schopností
    backendu; neshoda zablokuje dokončení a zachová původní cíl;
  - testy pokryjí shodnou kopii, poškozený/zkrácený soubor, chybějící
    položku, symlink a chybu čtení.
- Stav: **DONE** (2026-12-25). `rcommander_fs_local::copy::verify_copy`
  (interní, bez externího nástroje a bez SHA-256) přímo po blocích
  porovnává strukturu, typy, velikosti, obsah souborů a cíle symlinků;
  neshoda vrací `CoreError::Io` s `InvalidData` a přesnou cestou. `copy`
  ověřuje staging před instalací (soubor, symlink i strom), takže neshoda
  uklidí staging a zachová původní cíl; přesun mezi soubory/disky používá
  stejné ověření před odstraněním zdroje. Testy pokrývají shodnou kopii,
  poškození stejné velikosti, zkrácení, chybějící položku, změnu typu,
  změnu cíle symlinku, chybu čtení s přesnou cestou a zachování cíle při
  neshodě stagingu souboru i adresáře; `fs-remote` ověření zůstává pokryté
  existujícími testy přenosů.

### E7-T05 — Synchronizace adresářů

- Funkce: 047, 189, 190.
- Cíl: porovnat a synchronizovat adresáře jednosměrně i obousměrně podle
  schváleného plánu; před destruktivní změnou vždy zobrazit plán a vyžádat
  potvrzení.
- Závislosti: E4-T04, E7-T04.
- Soubory: `crates/search/src/compare.rs`,
  `crates/tui/src/{sync_dialog,sync_worker,app,lib,ui}.rs`.
- Akceptace:
  - plán obsahuje přesné cesty a typ změny (kopie, aktualizace, smazání);
  - tvorba ani aktualizace cíle nepoškodí existující data při chybě;
  - mazání cíle se nikdy neprovede bez výslovného potvrzení (scénář 9);
  - obousměrná synchronizace 191 není dostupná;
  - testy pokryjí jednostrannou synchronizaci, konflikt, potvrzení/odmítnutí
    mazání, chybu uprostřed a symlinky.
- Stav: **DONE** (2026-12-25). `plan_sync_directories` v
  `crates/search/src/compare.rs` vytváří deterministický jednosměrný plán
  s `SyncChangeKind::{Copy, Update, Delete}`, přesnými `PathBuf` zdroje a cíle,
  konflikty (typová neshoda, speciální soubory) a chybami čtení; překrývající
  se kořeny odmítne a `bidirectional_sync_available() == false`. TUI
  `SyncDialog` zobrazí plán a u trvalého mazání vyžádá druhé výslovné
  potvrzení se seznamem přesných cílů; `Esc` vždy zavře bez změny dat.
  `sync_worker` plánuje i provádí na pozadí přes `FileBackend` se stagingem a
  ověřením integrity, zastaví se na první chybě a bez potvrzení mazání
  neprovede. Akce `SynchronizeDirectories` (`Alt+Y`) platí pro dva různé
  lokální panely, read-only ji odmítne. Testy: 3 plánovací v `search`,
  4 dialogové, 6 workerových, 3 app a 1 vykreslovací + keymap/palette/config;
  povinné kontroly prošly (948 testů, 0 selhalo, 7 ignorovaných, release
  build bez varování). ADR-056.

### E7-T06 — Log operací a režim pouze pro čtení

- Funkce: 197, 198.
- Cíl: vést log operací bez hesel a citlivých údajů a vynutit read-only
  režim napříč backends, archivy, shellovými akcemi aplikace a UI.
- Závislosti: E7-T01, E5-T02.
- Soubory: `crates/core/src/{journal,...}.rs`, `crates/config/src/model.rs`,
  `crates/tui/src/...`, `crates/fs-local/src/...`, `crates/fs-remote/src/...`.
- Akceptace:
  - read-only režim blokuje všechny zápisy ve všech vrstvách srozumitelnou
    chybou; pro externí shell zobrazí varování, že mimo aplikaci nelze
    read-only vynutit;
  - log operací neobsahuje hesla, tokeny ani obsah souborů;
  - testy pokryjí každý typ zápisu v read-only režimu, log bez tajných údajů
    a chybové stavy.
- Stav: **DONE** (2026-12-27). `rcommander_core::oplog` přináší typované
  `OperationKind`/`OperationStatus`/`OperationLogEntry`, omezený `OperationLog`
  a sanitizér `sanitize_operation_detail`; záznamy neobsahují pole pro obsah
  souborů ani přihlašovací údaje, citlivé klíče, URL userinfo, autorizační
  hlavičky, FTP `PASS` a soukromé klíče se redigují na `<redacted>` a emitují
  se přes `tracing::info!`. `rcommander_core::readonly::ReadOnlyBackend`
  deleguje čtení/schopnosti a každý zápis odmítne `CoreError::ReadOnly`;
  `PanelBackends` jím obalí panely i připojené profily, `App` a event loop
  odmítají zápisové akce, dialogy i podstrčené `run_pending_*` požadavky
  (soubory, přejmenování, dávkové přejmenování/Undo, kopie, přesun, mazání,
  odkazy, chmod/chown, archivní zápisy, synchronizace, přenosy). Čtení,
  archivní test integrity a GIO otevření zůstávají povolené; editor a
  spuštění se odmítnou. Stavový řádek zobrazuje varování
  `READ-ONLY · external shells unrestricted`. Testy: core sanitizér/omezený
  log/emitované záznamy a `ReadOnlyBackend`, TUI read-only obal backendu,
  průřez všech zápisových akcí, zachycení logu bez hesel/obsahu, podstrčené
  požadavky včetně logu `Refused`, archivní worker, varování stavového řádku
  a acceptance scénář. Povinné kontroly prošly (`cargo test --workspace`:
  966 testů, 0 selhalo, 7 ignorovaných; release build bez varování).
  ADR-057.

### E7-T07 — Akceptační scénáře, dokumentace a regrese etapy 7

- Funkce: 047, 125–126, 184–190, 197–198.
- Cíl: ověřit scénář 9, přerušení přenosu bez poškození cíle a responzivitu
  při frontě; popsat limity a projít povinné kontroly.
- Závislosti: E7-T01 až E7-T06.
- Soubory: `docs/{architecture,decisions,security}.md`, `README.md`,
  `TASKS.md`, `PROGRESS.md`.
- Akceptace:
  - testy pokryjí frontu, pauzu/resume, souběh, integritu, sync, log a
    read-only režim;
  - dokumentace popíše stavy fronty, sync plán a read-only hranice;
  - povinné kontroly projdou.
- Stav: **DONE** (2026-12-27). `crates/tui/tests/acceptance.rs` přidává
  `scenario_9_sync_reviews_plan_and_requires_explicit_delete_confirmation`
  (plán → dialog → první `Enter` jen otevře potvrzení trvalého mazání →
  `Cancel` beze změny → druhé potvrzení → worker) a
  `interrupted_transfer_preserves_target_and_keeps_ui_responsive_with_queued_transfer`
  (blokovaný přenos, čekající položka ve frontě, responzivní paleta,
  zrušení se zachováním původního cíle a zdroje, úklid dočasných dat a
  dokončení čekajícího přenosu). Dokumentace `README.md`,
  `docs/{architecture,security,decisions}.md` popisuje scénář 9, frontu,
  sync plán, read-only hranice a známá omezení; `ADR-058`. Povinné
  kontroly a release build prošly (968 testů, 0 selhalo, 7 ignorovaných).

## Etapa 8 — Linux integrace (DONE)

Funkční rozsah: 159–161, 165–171, 173–177, 182–183, 195–196 (`SPEC.md`
§3.8, §3.9, §3.10 a §8). Funkce 178 (Git diff), 179 (Git commit/push/pull)
jsou **Neimplementovat**. E8-T01 až E8-T08 jsou hotové; etapa 8 je ověřená.

### E8-T01 — Vlastní akce, kontextové nabídky a asociace souborů

- Funkce: 159, 160, 161.
- Cíl: konfigurovat vlastní akce jako program + pole argumentů, vlastní
  kontextové nabídky a asociace souborů s předností systémového MIME,
  pokud není výslovně přepsána.
- Závislosti: E1-T08 (kontextová nabídka), E2-T13 (spouštění programů).
- Soubory: `crates/config/src/{model,lib}.rs`,
  `crates/tui/src/{app,palette,ui,lib}.rs`, `crates/app/src/launch.rs`,
  `crates/core/src/oplog.rs`, `crates/config/tests/example_config.rs`,
  `config.example.toml`.
- Akceptace:
  - akce se spouštějí bez shellu jako program + argumenty a bezpečně
    předávají cesty i s mezerami/metaznaky;
  - vlastní nabídky se vážou na kontext a nerozbijí výchozí ovládání;
  - systémové MIME asociace zůstávají výchozí, explicitní přepis má
    přednost; testy s falešnými programy a ne-UTF8 cestami.
- Stav: **DONE** (2026-12-27). Schéma `[custom_actions]`, `[context_menus]`
  a `[associations]` v `rcommander_config` validuje jedinečná ID akcí,
  neprázdné/bezřídicí popisky a programy, `{path}` nejvýše jednou v
  argumentech (nikdy v programu), známé akce, jedinečné vazby akce+kontext
  a přípony bez tečky/mezer/duplicit (case-insensitive). Akce se v paletě
  a kontextové nabídce zobrazí jako `Command::CustomAction`; výchozí
  položky zůstávají první a vlastní se připojí podle kontextu
  `entry`/`file`/`directory`/`panel`. `App` řeší výslovnou asociaci před
  interní detekcí archivu i GIO; bez asociace zůstává výchozí `gio open`
  a chování archivů. `Launcher::run_custom_action` spouští program + `OsString`
  argumenty bez shellu, zachovává mezery, metaznaky i non-UTF8 bajty cesty
  a vrací typované chyby pro neznámou akci, neplatný program/argument,
  více `{path}`, chybějící program, relativní cestu a nenulový exit.
  Read-only režim i vzdálené panely vlastní akce odmítnou; výsledek se
  loguje jako `OperationKind::CustomAction` (`Succeeded`/`Failed`/`Refused`)
  bez obsahu souboru. Testy: konfigurace (parsování, validace, výchozí
  hodnoty, ukázkový config), paleta/kontextové nabídky a jejich vykreslení,
  výběr cíle a precedence asociací v `App`, spuštění falešných programů
  v `Launcher` (mezery, metaznaky, non-UTF8, chyby) a event-loop log/odmítnutí
  read-only. Při povinném ověření byla navíc opravena časová podmínka
  `OperationQueue::cancel`: manažer potvrdí aplikaci zrušení před návratem,
  takže worker blokovaný v I/O už po uvolnění brány necommitne cíl; přidán
  regresní test. `SPEC.md` beze změny, žádná nová závislost; 178/179 nejsou
  implementované.

### E8-T02 — Integrovaný příkazový řádek, historie a doplňování

- Funkce: 165, 166, 167, 168.
- Cíl: zpřístupnit spodní příkazový řádek pro systémové příkazy, historii
  příkazů a doplňování cest bez blokování UI.
- Závislosti: E2-T13, E1-T05.
- Soubory: `crates/tui/src/{input,app,ui,lib}.rs`,
  `crates/core/src/...`, `crates/app/src/launch.rs`.
- Akceptace:
  - příkaz se zadává v dolním řádku, `Esc`/`Ctrl+C` ho zruší bez spuštění;
  - historie se ovládá šipkami a nemíchá se s historií adresářů;
  - doplňování cest respektuje non-UTF8 cesty a nepanikaří;
  - spouštění je program + argumenty bez shellu; shellové příkazy jen po
    explicitní akci a s varováním v read-only režimu;
  - testy pokryjí zadání, historii, doplnění, neplatný příkaz a chybový stav.
- Stav: **DONE** (2026-12-28). Nový čistý modul `crates/tui/src/command_line.rs`
  drží příkazový řádek jako raw bajty (`Vec<u8>`), takže dokončená non-UTF8
  cesta zůstane beze změny až do `OsString` argumentu; `parse_command`
  rozdělí vstup na program + literální argumenty bez expanze proměnných,
  globů, redirekcí ani příkazové substituce (jednoduché uvozovky zachovají
  každý bajt, dvojité povolí `\` escape, zpětná lomítka escapují další bajt)
  a jediný explicitní shell je úvodní `!` (`ParsedCommand::Shell`). `App`
  přidává akci `CommandLine` s výchozí vazbou `Alt+Shift+L` (50 výchozích
  vazeb), stav `CommandLine` zobrazovaný na spodním stavovém řádku včetně
  kurzoru, upozornění na explicitní shell a read-only varování. `Esc` i
  `Ctrl+C` během editace příkazový řádek zruší bez spuštění (vědomá výjimka
  z globálního force-quit, mimo editaci `Ctrl+C` stále ukončuje); šipky
  nahoru/dolů procházejí oddělenou `CommandHistory` (nesouvisí s
  `DirectoryHistory` panelů), `Tab` doplňuje cesty v aktuálním lokálním
  adresáři včetně skrytých jen s tečkovým prefixem, mezer se a non-UTF8
  bajtů. `Launcher::run_command` spouští program + `OsString` argumenty přes
  `std::process::Command` bez shellu a ověřuje program/argumenty/pracovní
  adresář; `run_shell_command` je vyhrazen pro výslovný `!` a předá skript
  jako jediný argument `sh -c`. Event loop uvolní/obnoví terminál, loguje
  `OperationKind::CommandLine`/`Shell` (`Succeeded`/`Failed`/`Refused`) a
  read-only režim i vzdálený panel příkazy odmítnou s oznámením a varováním
  `READ-ONLY · external shells unrestricted`. Testy pokrývají editaci,
  zrušení, historii, doplnění (mezi jiným non-UTF8 a chybějící adresář),
  neplatnou syntaxi, neznámý program/nulový exit, explicitní shell,
  read-only odmítnutí, logování a vykreslení stavového řádku. Bez nové
  závislosti; ADR-060; 178/179 zůstávají neimplementované.

### E8-T03 — Přepnutí do shellu a terminál v adresáři

- Funkce: 169, 170, 171, 173.
- Cíl: otevřít Bash/Zsh a terminál v aktuálním adresáři jako externí
  program bezpečně, s obnovením terminálu po návratu.
- Závislosti: E2-T13.
- Soubory: `crates/app/src/launch.rs`, `crates/tui/src/{lib,app}.rs`,
  `crates/config/src/model.rs`.
- Akceptace:
  - Bash/Zsh se spouští podle konfigurace/`SHELL` s korektními argumenty,
    bez shellové interpolace cesty;
  - terminál se při spuštění uvolní a po návratu obnoví i při chybě;
  - chybějící program nebo chybný exit kód se zobrazí jako oznámení;
  - testy s falešnými skripty a pty ověří argumenty a obnovení terminálu.
- Stav: **DONE** (2026-12-28). Implementace už existuje v commitu
  `9c331e4`: `Launcher` vybírá nakonfigurovaný shell, `$SHELL` nebo `/bin/sh`,
  samostatně spouští Bash/Zsh a terminál jako program + argumenty, pracovní
  adresář předává přes `current_dir` a `{path}` nahrazuje v nejvýše jednom
  argumentu. TUI uvolní a obnoví terminál a loguje úspěch/chybu/odmítnutí;
  akce jsou konfigurovatelné v keymapě a paletě. Existují falešné programové
  testy i PTY test obnovení terminálu. Povinné kontroly na Ubuntu prošly:
  fmt, check, clippy, test (1 028 prošlých, 0 selhalo, 7 ignorovaných)
  a release build; celý výstup je v `log-cargo.txt`. Zatím žádná nová
  závislost; ADR-061.

### E8-T04 — Spouštění skriptů a předání výběru

- Funkce: 174, 175, 176.
- Cíl: spustit skript nebo příkaz nad vybranými soubory s bezpečným
  předáním výběru a více souborů jako samostatných argumentů.
- Závislosti: E8-T02, E2-T13.
- Soubory: `crates/app/src/launch.rs`, `crates/tui/src/{app,ui}.rs`,
  `crates/config/src/{model,keymap}.rs`, `crates/config/tests/example_config.rs`,
  `config.example.toml`, `docs/{decisions,keybindings,security}.md`,
  `README.md`, `TASKS.md`, `PROGRESS.md`.
- Akceptace:
  - skript dostane přesné cesty jako argumenty, nikdy neinterpolované do
    shellového řetězce;
  - prázdný výběr i příliš mnoho argumentů mají srozumitelné chování;
  - testy pokryjí jeden/více souborů, mezery a metaznaky v názvech,
    non-UTF8 cesty a chybu programu.
- Stav: **DONE** (2026-12-28). Akce `RunCommandWithSelection`
  (`Alt+Shift+F`, paleta) otevře command line a předá označené cesty jako
  samostatné `OsString` argumenty; bez značek použije aktuální položku.
  Explicitní `!` shell je v této akci odmítnut, prázdný panel ohlásí důvod
  a launcher odmítá více než 1 024 argumentů před spuštěním. Testy pokrývají
  aktuální položku, víc označených cest včetně non-UTF8, prázdný panel,
  odmítnutí shellu, keymapu, vykreslení a limit launcheru. V logu z
  2026-12-28 byly nalezeny formátovací rozdíly; po spuštění rustfmt a
  zopakování povinných kontrol všechny kontroly prošly. Označené cesty se
  předávají stabilně v pořadí položek panelu.
  Bez nové závislosti.

### E8-T05 — Git status v panelu

- Funkce: 177.
- Cíl: zobrazit read-only Git status aktuálního adresáře v panelu/stavovém
  řádku, bez Git diff/commit/push/pull.
- Závislosti: E1-T05, E1-T06.
- Soubory: `crates/search/src/...` nebo `crates/core/src/...`,
  `crates/tui/src/{app,ui,lib}.rs`, `crates/tui/src/git_status_worker.rs`,
  `docs/{architecture,security,decisions}.md`, `README.md`.
- Akceptace:
  - stav se obnovuje asynchronně pro aktivní lokální adresář a zastaralý
    výsledek se nevykreslí po změně adresáře;
  - čistý/změněný stav, chybějící Git, adresář mimo repo a chyba Git mají
    poctivý text; non-UTF8 cesta se předává jako argument bez ztráty;
  - funkce 178 a 179 nejsou dostupné;
  - fake Git testy pokrývají čistý/špinavý stav, chybu, chybějící program,
    non-UTF8 cestu a worker.
- Stav: **DONE** (2026-12-28). Read-only Git status aktivního lokálního
  adresáře, ochrana zastaralých výsledků a falešné Git testy prošly při
  společném ověření povinnými příkazy.

### E8-T06 — Práce s root právy přes sudo/polkit

- Funkce: 182, 183.
- Cíl: zjistit, zda aplikace už běží jako root, a nabídnout explicitní
  jednorázové sudo pouze pro chmod/chown po odmítnutí lokálního backendu.
  Rozsah je minimum schválené uživatelem; ostatní operace se neeskalují.
- Závislosti: E2-T10, E7-T06.
- Soubory: `crates/fs-local/src/...`, `crates/app/src/...`,
  `crates/tui/src/...`, `docs/security.md`.
- Akceptace:
  - aplikace zjistí, zda běží jako root; přímý backendový pokus předchází
    nabídce sudo a nabídka vznikne jen při `PermissionDenied`;
  - read-only, již root běžící aplikace a vzdálený backend sudo odmítnou;
  - dialog ukáže přesný typ operace a cestu, zrušení nic nespustí;
  - potvrzený chmod/chown spustí `sudo` jako program s oddělenými argumenty,
    po uvolnění terminálu, bez shellu a bez změny cíle;
  - falešné sudo testy ověří argumenty včetně non-UTF8 cesty, zamítnutí,
    chybějící program a bezpečné předání metaznaků.
- Stav: **DONE** (2026-12-28) po společné kontrole T04–T06 na Ubuntu.
  Implementováno je pouze uživatelem schválené minimum pro funkce 182–183;
  neznamená to eskalaci kopírování, mazání ani dalších zápisů. Bez nové
  závislosti; ADR-064. Povinné fmt/check/clippy/test/release kontroly
  po opravě formátování prošly.

### E8-T07 — Pracovní relace a obnovení poslední relace

- Funkce: 195, 196.
- Cíl: ukládat dvojice cest pracovních relací (nikoli UI záložky) a umět
  obnovit poslední relaci.
- Závislosti: E1-T07 (historie/oblíbené).
- Soubory: `crates/config/src/{model,load}.rs`, `crates/tui/src/{app,lib}.rs`,
  `config.example.toml`.
- Akceptace:
  - relace ukládá přesné cesty jako bezpečná data, validuje je a neukládá
    žádné tajné údaje;
  - obnovení poslední relace funguje i s neexistujícími cestami (poctivé
    oznámení, ne pád);
  - testy s izolovanými XDG adresáři pokryjí uložení, načtení, obnovu,
    neexistující cestu a poškozený soubor.
- Stav: **DONE** (2026-12-28). `SessionStore` ukládá poslední absolutní
  dvojici cest samostatně do `session.toml` vedle konfigurace; hexadecimální
  reprezentace zachová non-UTF8 bajty a atomický soubor má oprávnění `0600`.
  TUI při startu obnoví existující adresáře, chybějící nahradí aktuálním
  adresářem s oznámením a při normálním ukončení uloží aktuální dvojici.
  Testy pokrývají přesný roundtrip, non-UTF8, XDG resolver,
  chybějící/poškozený soubor, režim souboru i dostupnost obnovených
  adresářů. Povinné fmt, check, Clippy, workspace test a release build
  prošly. První workspace běh v sandboxu selhal na dvou omezeních prostředí;
  opakovaný běh mimo sandbox prošel. Bez nové závislosti; ADR-065.

### E8-T08 — Akceptační scénáře, dokumentace a regrese etapy 8

- Funkce: 159–161, 165–171, 173–177, 182–183, 195–196.
- Cíl: ověřit shellovou integraci a Linux chování, popsat bezpečnostní
  hranice a projít povinné kontroly.
- Závislosti: E8-T01 až E8-T07.
- Soubory: `docs/{architecture,security,decisions,keybindings}.md`,
  `README.md`, `TASKS.md`, `PROGRESS.md`.
- Akceptace:
  - testy pokryjí vlastní akce, příkazový řádek, shell, skripty, git status,
    sudo/polkit a relace;
  - dokumentace popíše read-only varování pro externí shell a bezpečnostní
    pravidla;
  - povinné kontroly projdou.
- Stav: **DONE** (2026-12-28). Audit potvrdil testovací pokrytí vlastních
  akcí, příkazového řádku, explicitního shellu, spuštění nad výběrem, Git
  statusu, omezeného sudo a relací. Bezpečnostní a architektonická dokumentace
  odpovídá implementaci; ADR-062 až ADR-065 už neuvádějí blokované kontroly.
  Povinné `cargo fmt --all -- --check`, `cargo check --workspace --all-targets`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace` a `cargo build --release` prošly. Sedm volitelných
  integračních testů zůstalo ignorovaných kvůli potřebným izolovaným službám.

## Etapa 9 — Stabilizace (IN_PROGRESS)

Funkční rozsah: 200–201, audit, dokumentace, benchmarky a regresní testy
(`SPEC.md` §3.10, §7, §8, §9 a §10).

### E9-T01 — Unicode, non-UTF8 cesty a dlouhé cesty

- Funkce: 199, 200.
- Cíl: audit všech vrstev pro non-UTF8 názvy, Unicode normalizaci a dlouhé
  cesty; opravit místa, kde se cesta převádí na `String` pro rozhodování.
- Závislosti: etapy 4–8.
- Soubory: všechny dotčené crate a testy.
- Akceptace:
  - všechny operace používají `PathBuf`/`OsString` pro rozhodování a lossy
    převod jen pro zobrazení;
  - testy pokryjí dlouhé cesty, ne-UTF8 názvy v lokálním backendu, archivech,
    přejmenování, vyhledávání, relacích a CLI argumentech.
- Stav: **DONE**.

### E9-T02 — Výkon a responzivita

- Funkce: 201 (a scénář 8).
- Cíl: ověřit plynulost s desítkami tisíc položek, měřit start a působení
  na pozadí; výsledky zapsat pro konkrétní stroj, ne jako nepodložené
  tvrzení.
- Závislosti: etapy 4–8.
- Soubory: benchmark/testy v cratech, `PROGRESS.md`, dokumentace.
- Akceptace:
  - test/benchmark s 10 000 položkami ověří responzivitu UI při načítání,
    kopírování a výpočtu velikostí;
  - změří se start a spotřeba prostředků na konkrétním stroji;
  - žádné dlouhé I/O neběží v render smyčce.
- Stav: **DONE**.

### E9-T03 — Manuální akceptační scénáře a známá omezení

- Funkce: průřezové (001–202).
- Cíl: projít všech 10 scénářů `SPEC.md` §7 na Ubuntu (GNOME Terminal, tmux,
  SSH, kde je to relevantní) a sepsat známá omezení.
- Závislosti: E9-T01, E9-T02.
- Soubory: `README.md`, `docs/...`, `PROGRESS.md`.
- Akceptace:
  - každý scénář má zaznamenaný skutečný výsledek a podmínky prostředí;
  - známá omezení jsou poctivě uvedená, žádné nehotové funkce se netváří
    jako hotové;
  - ověří se, že žádná funkce označená **N** není v UI ani implementaci.
- Stav: **DONE** (2026-12-28, testové ověření). Všech deset scénářů má
  zaznamenaný skutečný výsledek, podmínky a známá omezení v
  `docs/acceptance.md`; funkce 162 je pokrytá integračními testy změněného
  i neplatného TOML a reloadu bez restartu. Automatické testy ani PTY nejsou
  vydávány za neprovedené desktopové/live varianty; chybějící GNOME/tmux a
  SFTP/SMB služby jsou uvedeny jako omezení. E9-T05 má ověřit finální běh
  testů na Linuxu.

### E9-T04 — Finální dokumentace a release

- Funkce: průřezové.
- Cíl: dokončit `README.md` (instalace samostatné binárky bez DEB, klávesy,
  ukázky), `docs/architecture.md`, `docs/security.md`,
  `docs/keybindings.md`, `docs/decisions.md`, `config.example.toml`,
  `TASKS.md` a `PROGRESS.md`.
- Závislosti: E9-T03.
- Soubory: `README.md`, `docs/*`, `config.example.toml`, `TASKS.md`,
  `PROGRESS.md`.
- Akceptace:
  - dokumentace odpovídá skutečnému chování a neobsahuje tajné údaje;
  - neexistuje DEB balíček ani zakázané funkce;
  - příklad konfigurace se parsuje a validuje.
- Stav: **DONE** (2026-12-28). README nyní popisuje sestavení a instalaci
  samostatné release binárky do `~/.local/bin` bez DEB a bezpečné prvotní
  založení konfigurace bez přepsání existujícího souboru. Dokumentace
  architektury, bezpečnosti, rozhodnutí a kláves odpovídá implementaci;
  `config.example.toml` parsují a validují existující integrační testy,
  které prošly v Ubuntu logu `dcea801`. Přidán postup finálního ověření
  v `docs/final-linux-check.md`.

### E9-T05 — Finální regresní ověření a release binárka

- Funkce: průřezové.
- Cíl: projít všechny povinné kontroly, sestavit release binárku a uzavřít
  produkt podle definice hotového projektu (`SPEC.md` §10).
- Závislosti: E9-T01 až E9-T04.
- Soubory: celý workspace.
- Akceptace:
  - `cargo fmt --all -- --check`, `cargo check --workspace --all-targets`,
    `cargo clippy --workspace --all-targets -- -D warnings`,
    `cargo test --workspace` a `cargo build --release` projdou;
  - release binárka se spustí na podporovaném Ubuntu a jsou doložené
    výsledky testů i známých omezení.
- Stav: **BLOCKED** do čerstvého Ubuntu běhu podle
  `docs/final-linux-check.md`. Předchozí log `dcea801` dokládá fmt, check,
  Clippy, workspace testy (1 058 prošlo, 0 selhalo, 7 ignorováno) a release
  build; finální běh má potvrdit aktuální HEAD a spuštění `--version`/`--help`
  z release binárky. Zde na Windows není Cargo dostupné.

### Dodatečný úkol — Nápověda klávesových zkratek

- Funkce: 003.
- Cíl: přidat in-app scrollovatelnou nápovědu klávesových zkratek dostupnou
  z výchozí vazby `Ctrl+/` a příkazové palety, konfigurovatelnou přes
  `[keybindings].keyboard_help`.
- Akceptace: vazba je validní a konfigurovatelná; dialog se otevře, scrolluje
  a zavře se `Esc`; klávesová nápověda je popsána v dokumentaci.
- Stav: **DONE** — ověřeno workspace check, Clippy, workspace testy a release
  build.
