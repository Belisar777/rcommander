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

## Etapa 2 — Lokální soubory

Rozsah dle `SPEC.md` §8: 023–027, 030, 032–044, 049–050, 132, 202. Etapa
začíná backendem a výpisem adresáře, teprve potom přibývají zápisy. Každá
operace se soubory musí mít test běžného průchodu, chybového stavu a izolaci
přes `tempfile`; nikdy se netestuje na skutečných uživatelských datech.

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
  `crates/tui/src/{dialog,app,ui}.rs`.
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
- Stav: **DONE**.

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
- Stav: **DONE**.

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

## Etapa 3 — Přejmenování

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

## Etapy 4–9

Zatím nerozčleněné na úkoly; čekají na výslovné schválení etapy 4.
Rozsah a pořadí určuje `SPEC.md` kapitola 8.
