# Rozhodnutí

Záznam technických rozhodnutí. Drobná bezpečná rozhodnutí se zapisují sem;
změny chování, rozsahu nebo rizikových operací vyžadují schválení uživatele.

## ADR-001 — Workspace a názvy balíčků

- **Datum:** 2026-12-15
- **Stav:** přijato
- **Kontext:** `SPEC.md` §4 předepisuje devět vrstev.
- **Rozhodnutí:** jeden workspace, adresáře `crates/<vrstva>`, balíčky
  `rcommander-<vrstva>`; binárka `rcommander` v `crates/app`.
- **Důvod:** názvy adresářů odpovídají specifikaci, prefix balíčků zabraňuje
  kolizím na crates.io a v `use` cestách.
- **Důsledky:** nové vrstvy vyžadují změnu `SPEC.md`.

## ADR-002 — Edition 2024, resolver 3, MSRV 1.85

- **Datum:** 2026-12-15
- **Stav:** přijato
- **Kontext:** vývoj probíhá na Rustu 1.93; edition 2024 je stabilní od 1.85.
- **Rozhodnutí:** `edition = "2024"`, `resolver = "3"`, `rust-version = "1.85"`.
- **Důvod:** aktuální jazykové a lint vlastnosti bez zbytečně vysokého MSRV.
- **Důsledky:** CI používá stabilní toolchain; starší distribuce s Rustem < 1.85
  nejsou podporované.

## ADR-003 — Minimální závislosti v etapě 0

- **Datum:** 2026-12-15
- **Stav:** přijato
- **Kontext:** `AGENTS.md` §3 vyžaduje konkrétní důvod pro každou novou crate.
- **Rozhodnutí:**
  - `thiserror` — typované chyby s `source()` bez ručního boilerplate (core);
  - `tracing` + `tracing-subscriber` (`env-filter`, `fmt`) — logování do stderr
    s `RUST_LOG`, doporučeno ve `SPEC.md` §4;
  - `tempfile` — pouze dev-dependency pro izolované testy.
- **Odmítnuto v etapě 0:** `clap` (vlastní parser stačí pro `--help`/`--version`),
  `tokio` (asynchronní běh potřebuje až fronta přenosů, etapa 6–7),
  `ratatui`/`crossterm` a `serde`/`toml` (etapa 1, až bude co zobrazovat a
  načítat), `unicode-normalization` (etapa 3, odstranění diakritiky).
- **Důsledky:** každou další závislost je nutné zapsat sem s důvodem, licencí a
  kontrolou údržby.

## ADR-004 — Vlastní CLI parser

- **Datum:** 2026-12-15
- **Stav:** přijato (přehodnotit v etapě 8)
- **Kontext:** etapa 0 potřebuje jen `-h/--help` a `-V/--version`.
- **Rozhodnutí:** ruční parser v `crates/app/src/cli.rs`, argumenty jako
  `OsString`, neznámý argument = exit kód 2 a chyba na stderr.
- **Důvod:** žádná závislost a plná kontrola nad ne-UTF8 argumenty.
- **Důsledky:** až CLI získá profily připojení a více přepínačů (etapa 6–8),
  znovu posoudit `clap` a zapsat rozhodnutí.

## ADR-005 — Logování

- **Datum:** 2026-12-15
- **Stav:** přijato
- **Rozhodnutí:** `tracing` do stderr, filtr z `RUST_LOG`, výchozí úroveň
  `info`. Log nikdy neobsahuje hesla, tokeny ani obsah souborů (funkce 197).
- **Důvod:** stdout zůstává volný pro výstup CLI; tajné údaje nesmí uniknout.
- **Důsledky:** logovací cíle a úrovně se musí otestovat u síťových operací
  v etapě 6.

## ADR-006 — Jazyk kódu a dokumentace

- **Datum:** 2026-12-15
- **Stav:** přijato
- **Rozhodnutí:** identifikátory, komentáře a chybové zprávy v kódu anglicky;
  projektová dokumentace (`README.md`, `docs/`, `TASKS.md`, `PROGRESS.md`)
  česky, protože zadání a `SPEC.md` jsou v češtině.
- **Důvod:** čitelnost pro uživatele zadání i běžné Rust nástroje.

## ADR-007 — Lint politika

- **Datum:** 2026-12-15
- **Stav:** přijato
- **Rozhodnutí:** workspace lints: `unsafe_code = "forbid"`,
  `missing_docs`/`missing_debug_implementations` = warn, Clippy `all` + `dbg_macro`
  + `todo`. CI spouští Clippy s `-D warnings`.
- **Důvod:** chyby se mají řešit, ne umlčovat; `unsafe` nemá v projektu místo.
- **Důsledky:** veřejné položky musí mít dokumentaci; dočasná výjimka vyžaduje
  komentář s odůvodněním.

## ADR-008 — Chování skeleton binárky

- **Datum:** 2026-12-15
- **Stav:** přijato
- **Kontext:** hrozí, že kostra bude vypadat jako hotový produkt.
- **Rozhodnutí:** spuštění bez argumentů vypíše název, verzi a explicitní
  upozornění, že panely, klávesy, konfigurace a operace nejsou implementované;
  proces skončí kódem 0. Neznámý argument = kód 2.
- **Důvod:** požadavek `AGENTS.md` „nepředstírej dokončení“.
- **Důsledky:** text se v etapě 1 nahradí skutečným TUI; test na „not implemented“
  se tehdy odstraní spolu s ním.
- **Aktualizace (E1-T02):** konfigurace se už načítá, proto oznámení uvádí jen
  chybějící části (panely, klávesy, operace) a test ověřuje, že oznámení
  nepředstírá hotové funkce.

## ADR-009 — Test fixtures a izolace

- **Datum:** 2026-12-15
- **Stav:** přijato
- **Rozhodnutí:** fixtures v `tests/fixtures/`, dokumentované v
  `tests/fixtures/README.md`; mutující testy nejprve kopírují do `tempfile`.
  Nikdy se nepoužívají reálná uživatelská data ani produkční servery.
- **Důvod:** `AGENTS.md` §5 a §6.
- **Důsledky:** nová fixture vyžaduje řádek v tabulce a mající etapu.

## ADR-010 — Práce s ne-UTF8 cestami a argumenty

- **Datum:** 2026-12-15
- **Stav:** přijato
- **Rozhodnutí:** cesty a argumenty se zpracovávají jako `PathBuf`/`OsString`;
  převod na `String` jen pro zobrazení přes `to_string_lossy`, nikdy pro
  rozhodování o operaci.
- **Důvod:** Linux nevyžaduje UTF-8 názvy; ztráta dat nesmí vzniknout kvůli
  kódování (funkce 199).
- **Důsledky:** chybové zprávy používají lossy převod; testy musí zahrnout
  ne-UTF8 argument.

## ADR-011 — Závislosti `serde` a `toml` (etapa 1)

- **Datum:** 2026-12-15
- **Stav:** přijato
- **Kontext:** E1-T01 potřebuje deklarativní schéma konfigurace a čtení TOML
  (funkce 147, 148); ruční parser by byl zbytečný a rizikový.
- **Rozhodnutí:** `serde` 1.0 (MIT OR Apache-2.0) s `derive` a `toml` 1.2
  (MIT OR Apache-2.0, MSRV 1.85, výchozí featury `std, serde, parse, display`).
  Ověřeno `cargo info`: obě crate aktivně udržované, licence kompatibilní,
  `toml` vyžaduje stejné MSRV jako projekt.
- **Důvod:** `SPEC.md` §4 doporučuje `serde`/`toml`; shoda verzí s MSRV.
- **Důsledky:** konfigurační schéma musí zůstat kompatibilní s `toml` 1.x;
  nové verze se neuvolňují bez testů (`crates/config/tests/example_config.rs`).

## ADR-012 — Striktní schéma: neznámé klíče jsou chyba

- **Datum:** 2026-12-15
- **Stav:** přijato
- **Kontext:** `SPEC.md` požaduje validaci a diagnostiku chybných voleb;
  překlep v klíči by jinak tiše použil výchozí hodnotu.
- **Rozhodnutí:** `#[serde(deny_unknown_fields)]` na všech sekcích; chybějící
  klíče naopak doplní výchozí hodnoty (`#[serde(default)]`).
- **Důvod:** bezpečnější chování — uživatel se dozví, že jeho volba neplatí.
- **Důsledky:** konfigurace z novější verze aplikace se ve starší verzi odmítne
  s chybou. Je to vědomé; případná migrace schématu je nové rozhodnutí.

## ADR-013 — Výchozí hodnoty a meze konfigurace

- **Datum:** 2026-12-15
- **Stav:** přijato
- **Rozhodnutí:**
  - `general.show_hidden = false`, `general.confirm_delete = true`
    (skryté položky jen na vyžádání, mazání vždy s potvrzením);
  - `panels.layout = "dual"` (jediná varianta), `panels.sort_by = "name"`;
  - `keybindings.profile = "default"`, `command_palette = "Ctrl+P"`,
    `create_file = "Ctrl+N"` (bez F1–F10);
  - `external.editor = ["nano", "{path}"]`, editor musí obsahovat `{path}`
    a nesmí obsahovat NUL;
  - `transfers.concurrency = 2`, povoleno 1–16 (`MAX_CONCURRENCY`).
- **Důvod:** rozumné chování bez konfigurace; horní mez souběžnosti brání
  vyčerpání prostředků, dolní mez 1 nedává smysl.
- **Důsledky:** změna mezí nebo výchozích hodnot je změna chování → do
  `docs/decisions.md` a `config.example.toml`.
- **Poznámka:** úplné parsování klávesových zkratek a detekce konfliktů patří do
  E1-T03; nyní se validuje jen neprázdnost a nepřítomnost řídicích znaků.

## ADR-014 — Načtení konfigurace a bezpečný reload

- **Datum:** 2026-12-15
- **Stav:** přijato
- **Kontext:** funkce 162 vyžaduje načítání změn TOML za běhu, ale chybná
  konfigurace nesmí shodit běžící aplikaci ani tiše změnit chování.
- **Rozhodnutí:**
  - cesta se řídí XDG: absolutní `XDG_CONFIG_HOME` vyhrává, relativní nebo
    prázdná hodnota se ignoruje a použije se `$HOME/.config`; bez obou
    proměnných vrací `ConfigLoadError::PathUnavailable` a binárka pokračuje
    s výchozími hodnotami;
  - chybějící soubor při startu není chyba (výchozí hodnoty,
    `ConfigSource::Defaults`);
  - nečitelný soubor, nevalidní UTF-8 i neplatný TOML jsou chyba s cestou;
  - `ConfigStore::reload()` při jakékoli chybě **zachová poslední úspěšnou
    konfiguraci** a chybu vrátí volajícímu;
  - zmizení souboru za běhu vrací `ReloadOutcome::FileMissing` a také
    zachovává aktivní konfiguraci (dočasná nepřítomnost při atomickém uložení
    souboru nesmí změnit nastavení, zejména ne vypnout potvrzení mazání);
  - znovuobjevení souboru se aplikuje jako `Changed`;
  - reload je explicitní volání; sledování souboru a načasování patří do TUI.
- **Důvod:** bezpečnost dat a předvídatelné chování při překlepu v konfiguraci.
- **Důsledky:** po smazání souboru zůstává do restartu platná poslední
  konfigurace; restart použije výchozí hodnoty. Testy pokrývají každý přechod
  (`crates/config/tests/load_config.rs`).
- **Aktualizace (E9-T03):** TUI poskytuje explicitní `ReloadConfiguration`
  z palety a výchozí `Alt+Shift+U`. Automatické sledování souboru není
  požadováno; úspěšný reload aplikuje novou konfiguraci/keymap bez restartu,
  chyba nebo chybějící soubor ponechá poslední platné nastavení.

## ADR-015 — Gramatika klávesových zkratek a profily

- **Datum:** 2026-12-15
- **Stav:** přijato
- **Kontext:** funkce 003, 150–154 vyžadují konfigurovatelné klávesy bez
  závislosti na F1–F10, detekci konfliktů a srozumitelné chyby.
- **Rozhodnutí:**
  - zápis `Modifier+Key`, modifikátory `Ctrl`/`Control`, `Alt`/`Meta`/`Opt`,
    `Shift`; názvy kláves `Tab`, `Enter`, `Esc`, `Backspace`, `Delete`,
    `Insert`, `Home`, `End`, `PageUp`/`PgUp`, `PageDown`/`PgDn`, šipky,
    `Space` a `F1`–`F24`; jednopísmenné/znakové klávesy jsou povoleny;
  - parsování je case-insensitive, mezery kolem `+` se ignorují, kanonický
    výpis (`Ctrl+Shift+P`, `F5`) lze parsovat zpět na stejnou zkratku;
  - aliasy odpovídající stejnému bajtu v terminálu: `Ctrl+M` → `Enter`,
    `Ctrl+I` → `Tab`, `Ctrl+H` → `Backspace`, `Ctrl+[` → `Esc` (jen pro holý
    Ctrl, ne s dalšími modifikátory);
  - profil `default` odmítá `F1`–`F10` s vysvětlením a odkazem na profil `mc`;
    `F11`–`F24` jsou povolené i v `default`; profil `mc` povoluje vše;
  - nová vazba pro akci **nahradí** její předchozí zkratku (uživatel skutečně
    přepíše výchozí hodnotu), stejná zkratka pro stejnou akci je no-op;
    stejná zkratka pro jinou akci je konflikt s názvem obsazené akce.
- **Důvod:** bezpečné a předvídatelné přemapování; konflikt `Ctrl+I` vs `Tab`
  by jinak vypadal jako funkční vazba, která nikdy nedorazí.
- **Důsledky / omezení:** znak `+` nelze použít jako klávesu (oddělovač);
  rozlišení `Ctrl+Shift+<písmeno>` závisí na terminálu a vědomě se
  nevyhodnocuje jako nedoručitelné. Ověření na GNOME Terminal, tmux a SSH patří
  do etapy 9 (`SPEC.md` §5).
- **Testy:** `crates/config/src/keymap.rs` (parsování, aliasy, konflikty,
  profily) a integrace v `model.rs` (`Config::keymap`).

## ADR-016 — TUI: Ratatui, terminálové barvy a start jen v terminálu

- **Datum:** 2026-12-15
- **Stav:** přijato
- **Kontext:** funkce 001, 002, 010 a 022 potřebují vykreslení dvou panelů,
  zvýraznění typů souborů a barvy odvozené z terminálu. Zároveň se nesmí rozbít
  piping výstupu, testy bez terminálu ani obnovení terminálu při chybě.
- **Rozhodnutí:**
  - použít `ratatui` **0.29** s výchozím crossterm backendem (crossterm 0.28
    je tranzitivní závislost, typy se bere přes `ratatui::crossterm`); licence
    MIT, MSRV 1.74, tedy pod workspace MSRV 1.85. Nejnovější `ratatui` 0.30.2
    vyžaduje Rust 1.88; jeho nasazení by znamenalo zvýšit MSRV, což je samostatné
    rozhodnutí, ne vedlejší efekt této etapy. Až se MSRV změní, upgrade prověří
    ADR-002;
  - inicializace přes `ratatui::try_init()` a ukončení přes `ratatui::restore()`
    i při chybě; `try_init` instaluje panic hook, který terminál obnoví při
    panice. Ověřeno v pty: alternate screen se zapne i vypne právě jednou;
  - TUI se spouští **jen když je standardní výstup terminál** (`IsTerminal`).
    Při piping/sběru výstupu se vypíše poctivé oznámení a žádné escape
    sekvence; `TuiError::NotATerminal` je obranná pojistka pro přímé volání;
  - barvy jsou pouze pojmenované ANSI barvy (`Blue`, `Cyan`, `Green`,
    `Magenta`), nikdy RGB/24-bit, takže platí paleta a kontrast terminálu:
    adresář tučně modrý, symlink cyan, spustitelný soubor zelený, archiv
    magenta, běžný soubor výchozí;
  - `NO_COLOR` se řídí <https://no-color.org>: přítomná neprázdná hodnota
    vypne všechny foreground barvy; aktivní panel zůstává odlišen tučným
    řezem, který není barva;
  - `Esc` ukončí aplikaci, dokud neexistují dialogy; až vzniknou, spotřebují
    `Cancel` dřív. `Ctrl+C` ukončuje vždy a zpracovává se před keymapou, protože
    v raw módu nepřijde jako signál;
  - smyčka je jednovláknová a blokuje na `event::read`; překreslení po resize
    řeší další iterace. Dlouhé operace v dalších etapách nesmí tuto smyčku
    blokovat (fronta úloh, etapa 7).
- **Důvod:** bezpečný start/ukončení, žádné rozbité roury a barvy, které
  respektují nastavení terminálu.
- **Důsledky / omezení:** `EntryKind` je view typ; mapování metadat na typ
  souboru patří do `fs-local` (etapa 2), TUI nesmí duplikovat filesystem
  logiku. Panely zatím zobrazují poctivý placeholder, protože výpis adresáře
  je etapa 2. Keymapa obsluhuje jen akce existující v této etapě (Tab, Esc).
- **Testy:** `crates/tui/src/{theme,panel,app,input,ui,lib}.rs` (42 testů,
  včetně `TestBackend` vykreslení a stylů) a end-to-end test, že piping
  neobsahuje escape sekvence.

## ADR-017 — Navigace, skryté soubory, myš a stavový řádek

- **Datum:** 2026-12-15
- **Stav:** přijato
- **Kontext:** funkce 002, 004, 005 a 006 potřebují ovladatelný shell ještě
  před výpisem adresáře (etapa 2). Kurzor, označování a myš musí fungovat bez
  souborového I/O, být testovatelné bez terminálu a nesmí rozejít to, co je
  vidět, s tím, na co kliknutí dopadne.
- **Rozhodnutí:**
  - `Panel` je čistý view model: seznam `PanelEntry`, kurzor, scroll, značky
    a výška viewportu. Nezná filesystem; naplní ho `fs-local` v etapě 2.
  - skrytý soubor je název začínající tečkou kromě `.` a `..`, protože ty jsou
    navigační položky. Filtr je jen v panelu, zdrojová data zůstávají celá;
  - skryté soubory přepíná akce `ToggleHidden`, výchozí `Alt+H`
    (`keybindings.toggle_hidden`). Výchozí profil používá `Alt+H`, protože
    `Ctrl+H` je v terminálu `Backspace` (ADR-015); volba platí pro oba panely;
  - pohyb je `Motion` (`Up`, `Down`, `PageUp`, `PageDown`, `Home`, `End`);
    stránka je výška vnitřní oblasti panelu. Kurzor se po každé změně zarovná
    (`reconcile`), takže zmenšení seznamu, přepnutí viditelnosti ani resize
    nenechají kurzor mimo data;
  - značky se ukládají podle jména, nikoli indexu. Skrytí souborů tak
    nezahodí výběr a po opětovném zobrazení zůstane;
  - geometrie je v `geometry.rs` a používají ji jak render, tak hit-test:
    spodní řádek zabírá poslední řádek, panely se dělí na polovinu (lichá šířka
    jde vpravo), vnitřek panelu je o okraj menší. Klik tak vždy míří na řádek,
    který uživatel vidí, včetně scrollu;
  - myš: levé tlačítko aktivuje panel a vybere kliknutou viditelnou položku;
    kolečko posouvá panel pod ukazatelem bez změny aktivního panelu. Pravé
    tlačítko, tažení a pohyb se ignorují, dokud kontextová nabídka (020)
    nevznikne v E1-T08. Zachycení myši se při ukončení i panice vypíná;
  - spodní řádek je stavový/ příkazový pruh: aktivní panel, pozice, počet
    značek, indikátor skrytých souborů, nápověda nebo oznámení. Zadávání
    a spouštění příkazů je funkce 165 etapy 8; tato etapa dodává pouze
    vykreslenou základnu, aby se 005 nepředstírala jako hotová nad rámec.
  - neimplementované akce (`Open`, `ParentDirectory`, `CommandPalette`,
    `CreateFile`) vypíšou poctivé oznámení ve spodním řádku místo tichého
    nicnedělání.
- **Důvod:** minimální, testovatelné chování bez souborového I/O; společná
  geometrie odstraňuje typickou chybu „klik o řádek vedle“.
- **Důsledky / omezení:** kurzor je index do viditelných položek, nikoli
  stabilní identita souboru; po skutečném výpisu adresáře (etapa 2) se stav
  po reloadu zarovná podle jména. Enter/Backspace zatím jen oznámí, že
  navigace adresářů přijde s backendem. myš vyžaduje terminál s reportingem
  pohybu; při selhání zapnutí se aplikace rozjede bez myši a zapíše varování.
- **Testy:** `crates/tui/src/panel.rs` (pohyb, hranice, scroll, značky,
  viditelnost), `geometry.rs` (dělení, klikací mapa, scroll offset),
  `app.rs` (akce, myš, hranice), `input.rs` (překlad kláves a myši),
  `ui.rs` (`TestBackend`: kurzor, značky, skryté položky, stavový řádek)
  a konfigurační testy `toggle_hidden`.

## ADR-018 — Řazení, sloupce a rychlé filtrování

- **Datum:** 2026-12-15
- **Stav:** přijato
- **Kontext:** funkce 007, 008 a 009 potřebují řadit položky panelu, zobrazovat
  metadata ve sloupcích a filtrovat seznam bez zásahu do zdrojových dat. Skutečná
  metadata dodá `fs-local` až v etapě 2, takže řešení musí být čistě view model
  testovatelný bez souborového I/O.
- **Rozhodnutí:**
  - řazení řeší `Panel::visible_entries(show_hidden)` nad uloženými
    `PanelEntry`; akce `CycleSort` (`Alt+S`, `keybindings.cycle_sort`) cyklí
    aktivní panel `Name → Size → Date → Extension`. Adresáře jsou vždy první,
    názvy se porovnávají bez ohledu na velikost písmen s vazbou podle přesného
    názvu, chybějící metadata jsou za známými hodnotami (velikost/datum vzestupně
    podle hodnoty, `None` na konec). Při shodě rozhoduje původní pořadí, takže
    řazení je stabilní;
  - sloupce se konfigurují v `panels.columns` (`Column`: `name`, `size`, `date`;
    výchozí `[name]`). `name` musí být přítomné právě jednou a žádný sloupec se
    nesmí opakovat. Šířka názvu dostane zbytek, velikost 10 buněk, datum 16 buněk.
    Při úzkém panelu se volitelné sloupce zahazují od konce, název zůstává.
    Velikost se formátuje v binárních jednotkách (`1.5 KiB`), datum jako UTC
    `YYYY-MM-DD HH:MM` ručním převodem bez nové závislosti; chybějící hodnota se
    zobrazí jako `-`. Ořez názvu respektuje Unicode šířku;
  - rychlé filtrování (`quick_filter`, výchozí `Ctrl+F`) je případově necitlivé
    hledání podřetězce v názvu po aplikaci filtru skrytých souborů. Filtr je
    uložený v panelu a nemění `entries()`; prázdný filtr nic nefiltruje.
    Režim úprav filtru pohlcuje klávesy: znaky a `Backspace` upravují text,
    `Enter` filtr ponechá a režim ukončí, `Esc` filtr vymaže a režim ukončí.
    `Ctrl+C` ukončí aplikaci vždy, i v režimu filtru. Po každé změně se kurzor
    zarovná na viditelné položky podle jména, pokud existují;
  - výchozí vazby `cycle_sort = "Alt+S"` a `quick_filter = "Ctrl+F"` jsou
    součástí keymapy a konflikt vazeb je chyba s názvem pole. Řazení platí jen
    pro aktivní panel; stavový řádek ukazuje klíč řazení, aktivní filtr a v režimu
    úprav prompt `Filter: …` s počtem shod;
  - prázdný panel po filtru zobrazí poctivou hlášku „No entries match the
    filter.“, nikoli falešná data.
- **Důvod:** panely zůstávají čistým, testovatelným view modelem; řazení,
  sloupce ani filtr nemění data a nevyžadují novou závislost.
- **Důsledky / omezení:** metadata (`size`, `modified`, `kind`) jsou zatím jen
  volitelné hodnoty view modelu, skutečné je naplní `fs-local` v etapě 2. Řazení
  aktuálně neukládá volbu do konfigurace (pouze výchozí `sort_by` při startu).
  Datum je zobrazeno v UTC, protože lokální časová zóna by vyžadovala další
  závislost; formát se může v pozdější etapě změnit. Klávesy v režimu filtru jsou
  pohlceny, takže přepínání panelů je nutné provést až po ukončení úprav filtru.
- **Testy:** `crates/config` (validace sloupců, výchozí vazby, počet vazeb),
  `crates/tui/src/panel.rs` (každý klíč, stabilita, chybějící metadata, filtr,
  Unicode), `columns.rs` (šířky, ořez, formát velikosti a data), `input.rs`
  (překlad filtrů), `app.rs` (cyklus řazení, úpravy filtru, kurzor),
  `ui.rs` (`TestBackend`: pořadí, sloupce, úzký panel, prompt, filtr, indikátor
  řazení).

## ADR-019 — Historie adresářů, oblíbené adresáře a informace o souboru

- **Datum:** 2026-12-15
- **Stav:** přijato
- **Kontext:** funkce 012, 013 a 016 patří do etapy 1, ale skutečný výpis
  adresáře a metadata souborů dodá `fs-local` až v etapě 2. Je třeba dodat
  užitečný, testovatelný model a UI bez souborového I/O, bez falešných dat a
  bez porušení podpory non-UTF-8 cest.
- **Rozhodnutí:**
  - **Historie adresářů (012):** každý panel má `DirectoryHistory` s cestami
    `PathBuf` a ukazatelem. `Panel::visit_directory` zapíše adresář a okamžitě
    vyčistí starý výpis, značky i filtr, aby se data předchozího adresáře
    nezobrazila pod novou cestou; klíč řazení zůstává. Opětovná návštěva
    stejného adresáře duplicitu nepřidá, návštěva po kroku zpět zkrátí
    dopřednou historii. Akce `HistoryBack`/`HistoryForward` (výchozí
    `Alt+Left`/`Alt+Right`, `keybindings.history_back`/`history_forward`)
    mění jen aktivní panel; bez další položky zobrazí poctivé oznámení.
    Aktuální cesta se zobrazí ve stavovém řádku. Non-UTF-8 cesty se v historii
    uchovají beze změny.
  - **Oblíbené adresáře (013):** konfigurovaný seznam `[favorites] entries`
    (`Favorite { name, path }`), výchozí prázdný. Validace odmítne prázdný nebo
    řídicí znaky obsahující název, duplicitní název, prázdnou či relativní
    cestu a NUL v cestě. TOML umí jen UTF-8 řetězce, takže oblíbené cesty
    zadané v konfiguraci jsou UTF-8; do historie se předávají jako `PathBuf`.
    Akce `ShowFavorites` (výchozí `Alt+B`, `keybindings.show_favorites`)
    otevře modální seznam s navigací `Up`/`Down`/`Home`/`End`, `Enter` přepne
    aktivní panel na vybraný adresář přes `visit_directory` (tím se zapíše do
    historie), `Esc` overlay zavře bez ukončení aplikace. Prázdný seznam
    zobrazí oznámení místo otevření overlay.
  - **Informace o souboru (016):** `FileInfo::for_entry` je čistý view model nad
    `PanelEntry` a aktuálním adresářem panelu. Zobrazuje název, typ, velikost,
    datum (UTC), příponu a adresář; chybějící hodnoty jsou `-`, řídicí znaky se
    v zobrazení nahradí `?`. `Action::FileInfo` (výchozí `Alt+I`,
    `keybindings.file_info`) otevře modální overlay; bez vybrané položky jen
    ukáže poctivé oznámení. `Esc` nebo opakované `Alt+I` overlay
    zavře místo ukončení aplikace. Overlay kreslí `geometry::dialog_area`,
    která se přizpůsobí malým terminálům.
  - Modální overlaye pohlcují ostatní akce kromě vlastní navigace/`Esc`;
    globální `Ctrl+C` zůstává nadále vynuceným ukončením. Nové výchozí vazby
    nepoužívají F1–F10 a konflikty hlásí keymapa s názvem pole jako dříve.
- **Důvod:** funkce jsou použitelné a testovatelné už v etapě 1 (historie a
  přepínání panelu, overlay oblíbených, přehled metadat) a v etapě 2 se pouze
  napojí na skutečný backend bez změny rozhraní.
- **Důsledky / omezení:** oblíbené adresáře jsou zatím jen ze konfigurace,
  bez interaktivního přidávání/odebírání; cesta v `[favorites]` musí být
  absolutní a UTF-8. Historie je v paměti a neukládá se mezi běhy. Informace o
  souboru ukazují jen metadata dostupná ve view modelu, ne oprávnění, vlastníka
  ani odkaz; ta doplní `fs-local` v etapě 2. Po výběru oblíbeného adresáře
  zůstane panel prázdný s poctivým placeholderem, protože výpis adresáře je
  etapa 2.
- **Testy:** `crates/config` (validace `[favorites]`, výchozí a přemapované
  vazby historie/oblíbených/informací), `history.rs` (historie, truncing,
  non-UTF-8), `panel.rs` (návštěva adresáře, návrat vpřed/vzad, čištění stavu),
  `info.rs` (metadata, chybějící hodnoty, control znaky), `app.rs` (akce
  historie, modální ovládání oblíbených a informací), `geometry.rs`
  (`dialog_area`), `ui.rs` (`TestBackend`: cesta ve stavovém řádku, overlay
  oblíbených s výběrem, informace o souboru a jejich zavření).

## ADR-020 — Příkazová paleta a kontextová nabídka myší

- **Datum:** 2026-12-15
- **Stav:** přijato
- **Kontext:** funkce 003 vyžaduje konfigurovatelné ovládání bez závislosti na
  F1–F10 a dostupnost operací z příkazové palety; funkce 020 přidává
  kontextovou nabídku myší. V etapě 1 zatím neexistují dialogy ani backend
  souborových operací, takže paleta a nabídka musí poctivě nabízet jen akce,
  které keymapa skutečně zná, a neimplementované akce nechat hlásit oznámení.
- **Rozhodnutí:**
  - **Model palety (`palette.rs`):** `CommandItem` nese akci, čitelný název
    (`Action::to_string`) a aktuální zkratku z `Keymap::chord_for`, takže
    přemapování v TOML se v paletě projeví bez duplikace seznamu vazeb.
    `all_command_items` vypíše všechny akce keymapy seřazené podle názvu;
    `fuzzy_score` je případově necitlivá uspořádaná podsekvence znaků (skóre
    zvýhodňuje souvislé shody a začátky slov). Prázdný dotaz vrací všechny
    položky, navigace se drží v mezích filtrovaných výsledků.
  - **Ovládání palety (003):** `Ctrl+P` (`keybindings.command_palette`) otevře
    modální overlay s dotazem a seznamem; v režimu palety `palette_input`
    překládá tisknutelné znaky bez Ctrl/Alt/Super, `Backspace`, `Enter`, `Esc`
    a `Up`/`Down`/`Home`/`End`. `Enter` zavře paletu a spustí vybranou akci
    přes běžný `App::handle_action`; prázdný výsledek `Enter` nespustí.
    `Esc` paletu zavře místo ukončení aplikace. Klávesové zkratky panelů se
    za paletou nepropagují; `Ctrl+C` zůstává vynuceným ukončením.
  - **Kontextová nabídka (020):** pravé tlačítko myši (`MouseButton::Right`)
    se překládá na `PointerKind::ContextMenu`. Klik aktivuje panel, u položky
    pod ukazatelem nastaví kurzor a nabídne akce pro položku (`entry_context_items`:
    open, toggle selection, file info, quick filter, cycle sort, toggle hidden
    files, favorite directories); na prázdném panelu nabídne jen akce panelu
    (`panel_context_items`, bez open). Nabídka je ukotvená u kurzoru a
    `geometry::context_menu_area` ji posune dovnitř terminálu, pokud by
    přetekla okraj. Ovládá se `Up`/`Down`/`Home`/`End`, `Enter` spustí
    vybranou akci a `Esc`/levý klik ji zavře. Modální overlaye pohlcují
    ukazatel myši; při jejich otevření se nabídka neotevře.
  - Kreslení používá stejné `dialog_area`/`context_menu_area` a pojmenované
    barvy jako ostatní overlaye; dlouhé seznamy se posouvají podle kurzoru.
- **Důvod:** paleta je jediný objevovatelný seznam všech akcí a jejich
  aktuálních zkratek, takže splňuje požadavek na dostupnost operací bez
  F-kláves; kontextová nabídka dává smysl i nad placeholder panelem a později
  se rozšíří o další akce bez změny modelu.
- **Důsledky / omezení:** paleta nabízí jen akce vázané v keymapě (výchozí i
  `mc` profil), nikoli nezařazené budoucí operace; neimplementované akce po
  výběru zobrazí dosavadní poctivé oznámení. Kontextová nabídka je dostupná
  jen pravým tlačítkem myši, bez klávesové zkratky, protože výchozí profil
  nesmí vyžadovat F-klávesy; pravé tlačítko funguje jen v terminálech, které
  myš dodávají (stejná podmínka jako u kliknutí). Plná funkčnost položek
  `open`, `parent directory` a `create file` přijde s etapou 2 a novými
  dialogy.
- **Testy:** `crates/config/src/keymap.rs` (`chord_for`), `palette.rs`
  (seznam akcí a zkratek, fuzzy shody a skóre, reset výběru, prázdný výsledek,
  kontextové položky, navigace nabídky), `input.rs` (překlad paletových kláves,
  pravé tlačítko), `geometry.rs` (`context_menu_area` a clamping),
  `app.rs` (otevření/spuštění/zrušení palety, modální pohlcení akcí a myši,
  pravé tlačítko nad položkou/prázdným panelem/statusem, spuštění nabídky,
  levý klik zavírání), `ui.rs` (`TestBackend`: paleta, dotaz, zkratky, prázdný
  výsledek, malý terminál, nabídka u ukazatele a u okraje).

## ADR-021 — TUI dialog konfigurace

- **Datum:** 2026-12-15
- **Stav:** přijato
- **Kontext:** funkce 164 vyžaduje konfigurační dialog v TUI. Etapa 1 nemá
  zapisovač `config.toml` ani dialogy souborových operací, ale musí umět
  měnit základní běhové volby bez F-kláves, s validací stejnými pravidly jako
  načítání konfigurace a bez tichého přepisu uživatelských dat.
- **Rozhodnutí:**
  - **Model dialogu (`config_dialog.rs`):** `ConfigDialog` drží pracovní kopii
    `Config`, kurzor a poslední chybu. `ConfigField` nabízí v pořadí
    `ShowHidden`, `ConfirmDelete`, `SortBy`, `SizeColumn`, `DateColumn`,
    `KeyProfile`; `rows()` vrací popisek a aktuální hodnotu pracovní kopie
    (`yes`/`no`, `name`/`size`/`date`/`extension`, `default`/`mc`).
    `change(ChangeDirection)` nejprve změní klon a teprve po úspěšném
    `Config::validate()` jej přijme; při chybě zůstane původní hodnota,
    uloží se text chyby a `change` vrátí `false`. Navigace `move_up`,
    `move_down`, `move_home`, `move_end` se drží v mezích a chybu vymaže.
  - **Ovládání a aplikace (164):** vazba `keybindings.config_dialog` má
    výchozí `Alt+C` (bez F-kláves, v profilu `default` i `mc`) a akce
    `Action::ConfigDialog` otevře modální dialog. Otevření zkopíruje živou
    konfiguraci a srovná `general.show_hidden` se skutečným stavem panelů.
    Dialog vlastní klávesnici přes `ConfigDialogInput`: `Up`/`Down`/`Home`/
    `End` navigují, `Left`/`Right`/`Space` mění hodnotu (u booleanů přepíná,
    u řazení a profilu cyklí oběma směry), `Enter` potvrdí a `Esc` zruší bez
    ukončení aplikace. `Enter` znovu validuje pracovní kopii a sestaví keymapu;
    po úspěchu přepíše živé nastavení shellu (skryté soubory, řazení obou
    panelů, sloupce, oblíbené adresáře z konfigurace a keymapu) a dialog
    zavře s oznámením, že změna platí jen pro tento běh. `Esc` zahodí pracovní
    kopii. Ostatní akce a události myši dialog pohlcuje; `Ctrl+C` zůstává
    vynuceným ukončením.
  - **Bez souborového I/O:** dialog nikdy nezapisuje `config.toml`; ukládání
    konfigurace do souboru zůstává mimo tuto etapu a vyžádá si vlastní
    bezpečný atomický zápis. Nespravované volby (jednotlivé klávesové vazby,
    externí editor, položky oblíbených adresářů a souběh přenosů) se v dialogu
    nemění a zůstávají v režii TOML souboru.
  - **Vykreslení (`ui.rs`):** dialog používá `dialog_area`, ohraničení a barvy
    ostatních overlayů, scrolluje seznam řádků podle kurzoru a do dvouřádkové
    patičky vypíše nápovědu, nebo zabalenou validační chybu místo nápovědy.
    Příliš malý terminál se vykreslí bez paniky.
- **Důvod:** pracovní kopie s validací před přijetím brání tomu, aby dialog
  nechal aplikaci v neplatném stavu (například `default` profil s `F1`), a
  výslovné potvrzení chrání uživatelova data v `config.toml`. Stejný model
  validace jako `Config::validate()` nevytváří druhá pravidla.
- **Důsledky / omezení:** změny z dialogu nejsou persistentní a po restartu
  zmizí, dokud je uživatel nezapíše do TOML; dialog zpřístupňuje jen šest výše
  uvedených voleb. Změna řazení aplikuje hodnotu na oba panely, kdežto `Alt+S`
  dál řadí jen aktivní panel. Otevření dialogu nesynchronizuje `panels.sort_by`
  s aktuálním řazením panelu, protože dialog edituje konfigurační výchozí
  hodnotu. Tvar vstupů dialogu je pevný (stejně jako navigace palety) a
  nerespektuje přemapování těchto kláves.
- **Testy:** `crates/tui/src/config_dialog.rs` (výchozí řádky, navigace a mazání
  chyb, přepínání booleanů, obousměrný cyklus řazení, kanonické sloupce,
  profily, odmítnutí neplatné změny profilu), `crates/config/src/{model,keymap}.rs`
  a `crates/config/tests/example_config.rs` (nová vazba a akce),
  `crates/tui/src/input.rs` (překlad dialogových kláves a ignorování
  zkratek), `crates/tui/src/app.rs` (pracovní kopie a zrušení, navigace a
  editace všech voleb, aplikace do shellu včetně oblíbených a obou panelů,
  odmítnutí neplatné změny, selhání aplikace s otevřeným dialogem, modalita
  vůči akcím a myši) a `crates/tui/src/ui.rs` (`TestBackend`: řádky a hodnoty,
  upravená hodnota, chybová zpráva místo nápovědy, malý terminál).


## ADR-022 — Vypuštění funkce 158 „Konfigurace příkazů“

- **Datum:** 2026-12-15
- **Stav:** přijato (rozhodnutí uživatele)
- **Kontext:** `SPEC.md` uváděl v rozsahu etapy 1 funkci 158 „Konfigurace
  příkazů“, ale nikde v něm nebyl popsán její obsah a členění úkolů
  E1-T01…E1-T09 ji nepokrývalo. Domýšlet nové schéma příkazů by znamenalo
  vytvořit funkci mimo schválený rozsah. Při uzavírání E1-T09 uživatel
  rozhodl: „158 zahodit“.
- **Rozhodnutí:** Funkce 158 se **neimplementuje**. V tabulce funkcí
  v `SPEC.md` je ID 158 zachováno a přeznačeno na **N** s vysvětlením
  „Neimplementovat“; ze seznamu funkcí etapy 1 v `SPEC.md` §8 i v `TASKS.md`
  byla odebrána. Žádné nové schéma ani kód pro konfiguraci příkazů se
  nepřidává. Ostatní funkce zůstávají beze změny: externí editor je funkce 157,
  vlastní akce a kontextové nabídky jsou 159–160 v etapě 8 a příkazový řádek
  je 165 v etapě 8.
- **Důvod:** Zachování číslování funkcí 001–202 a explicitní označení **N**
  brání tomu, aby se vypuštěná položka v budoucnu vydávala za hotovou nebo se
  bez schválení vrátila jako nová funkce.
- **Důsledky:** Rozsah etapy 1 se zmenšil; etapa 1 je po E1-T01…E1-T09
  uzavřená. Produkční kód se nemění, pouze dokumentace a rozsah. Testy
  zůstávají beze změny.
- **Ověření:** Po úpravě dokumentace prošly `cargo fmt --all -- --check`,
  `cargo check --workspace --all-targets`, `cargo clippy --workspace
  --all-targets -- -D warnings`, `cargo test --workspace` (305 testů)
  a `cargo build --release`.

## ADR-023 — Read-only rozhraní `FileBackend` a metadata lokálního backendu

- **Datum:** 2026-12-15
- **Stav:** přijato
- **Kontext:** Etapa 2 potřebuje jediné místo, kde vzniká výpis adresáře
  a metadata, aby TUI neopisovalo klasifikaci souborů a aby šlo později
  přidat vzdálené backendy a archivy bez změny volajících. Zároveň platí
  požadavek na přesné cesty včetně non-UTF-8 názvů a zákaz vymýšlet chybějící
  metadata. Zápisové operace ještě nejsou implementované, takže je nežádoucí
  je už deklarovat v rozhraní.
- **Rozhodnutí:** `rcommander-core` definuje `FileBackend` pouze s
  `capabilities`, `list` a `stat`; zápisové metody přibudou v úkolech, které
  je skutečně implementují. `FileEntry` drží přesný `OsString` název a
  `PathBuf` cestu, metadata jsou `Option<FileMetadata>`. `LocalBackend`
  klasifikuje podle `symlink_metadata` (finální symlink se nenásleduje),
  u symlinku ukládá surový cíl a příznak, zda cíl je adresář. Přerušený
  symlink zůstává ve výpisu. Když metadata jedné položky nelze přečíst,
  položka se neztratí, `metadata` je `None` a důvod se zaloguje; chyba výpisu
  celého adresáře se vrací jako `CoreError::Io` s cestou.
- **Důvod:** Rozhraní je malé, testovatelné bez terminálu a poctivé: co není
  implementované, není v traitě ani v `Capabilities`. Přesné cesty umožní
  pozdější operace i pro názvy, které nelze převést na `String`.
- **Důsledky:** TUI smí název zobrazit lossy, ale operace musí používat
  `PathBuf`/`OsString`. `Capabilities` se musí aktualizovat současně
  s implementací (resume zůstává `false` do etapy 7). Synchronní `list`/`stat`
  stačí pro výpis; dlouhé přenosy budou v etapě 7 v samostatné frontě.
- **Ověření:** Testy `rcommander-core` (pomocné typy) a
  `rcommander-fs-local` (běžný, skrytý a spustitelný soubor, adresář, symlink
  na adresář, přerušený symlink, non-UTF-8 název, chybějící cesta, soubor
  místo adresáře, adresář bez oprávnění).

## ADR-024 — Napojení panelů na `FileBackend` a navigace adresářů

- **Datum:** 2026-12-15
- **Stav:** přijato
- **Kontext:** Po E2-T01 existuje read-only backend, ale panely stále
  zobrazovaly placeholder. Bylo potřeba naplnit je skutečnými daty, aniž by
  se stav TUI stal závislý na terminálu nebo na konkrétním backendu, a zavést
  `Enter`/`Backspace` bez falešného tvrzení, že už umí otevírat soubory.
- **Rozhodnutí:** `App` zůstává čistý stav bez backendu. `Panel` drží
  `pending_listing: Option<PathBuf>`; event loop v `lib.rs` vezme požadavky
  přes `take_listing_requests`, zavolá `backend.list` a výsledek předá zpět.
  `Panel::apply_listing` aplikuje data jen tehdy, když cesta stále odpovídá
  aktuálnímu adresáři panelu, takže pomalý výpis nemůže přepsat novější
  adresář. Start načte aktuální pracovní adresář do obou panelů. `Enter`
  vstoupí do adresáře nebo symlinku na adresář, u běžného souboru zobrazí
  poctivé oznámení do E2-T13. `Backspace` přejde do nadřazeného adresáře
  a v kořeni oznámí, že výš už cesta nevede. Historie i oblíbené adresáře
  používají stejný mechanismus. Název se v panelu zobrazuje lossy, ale
  `PanelEntry::path` zůstává přesná cesta; archiv se pozná podle přípony jen
  pro barvu, obsah se nečte.
- **Důvod:** Oddělení stavu a I/O udržuje testy bez terminálu a bez
  skutečných adresářů. Kontrola aktuální cesty řeší pozdní výsledky bez
  globálního stavu. Poctivé oznámení u souborů zabrání tomu, aby Enter
  předstíral spuštění systémové aplikace dřív, než existuje GIO integrace.
- **Důsledky:** `rcommander-tui` nově závisí na `rcommander-core`;
  `rcommander-tui::run` přijímá `&dyn FileBackend` a `rcommander-app`
  předává `LocalBackend`. Lokální výpis je v etapě 2 synchronní a krátký;
  dlouhé přenosy patří do fronty etapy 7. Automatické sledování změn
  adresáře zůstává nevypnuté (funkce 017 je **N**); budoucí operace použijí
  `App::refresh_panels`.
- **Ověření:** Testy `rcommander-tui` (požadavek na výpis, aplikace
  a odmítnutí zastaralého výsledku, zachování starých položek při reloadu,
  mapování metadat a archivů, symlink na adresář, non-UTF-8 cesta, start obou
  panelů, `Enter` do adresáře i na soubor, `Backspace` a kořen, chybové
  oznámení, refresh) a testy `lib.rs` s `LocalBackend` nad `tempfile`.
  Manuální pty test ověřil výpis, vstup do podadresáře, návrat, přepínač
  skrytých souborů a čistý návrat terminálu.

## ADR-025 — Výběr podle masky a regexu, inverze a značky podle cesty

- **Datum:** 2026-12-16
- **Stav:** přijato
- **Kontext:** Funkce 033–036 rozšiřují označování z `Space` na dávkový výběr.
  Značky byly v etapě 1 klíčované zobrazeným `String` názvem, což je pro
  budoucí souborové operace nedostatečné: dva non-UTF-8 názvy mohou mít stejný
  lossy přepis a mazání či kopírování by pak sáhlo na špatnou cestu. Regex
  (036) vyžaduje skutečný regex engine; ruční implementace by byla riskantní
  a neúplná.
- **Rozhodnutí:** `Panel` ukládá značky jako `BTreeSet<PathBuf>`; `Space`,
  maska i inverze pracují s přesnými cestami. Maska podporuje `*` a `?`,
  porovnává celý název case-insensitive. Regex se kompiluje přes crate
  `regex` s `case_insensitive(true)`; neplatný vzor se zobrazí v dialogu
  a značky zůstanou beze změny. Maska i regex vybírají jen viditelné položky
  (respektují skryté soubory i rychlý filtr); inverze přepíná jen viditelné
  položky a značky mimo výběr zachová. Prázdný vzor je odmítnut. Dialog
  `SelectionDialog` je modální, ovládá se znaky, `Backspace`, `Enter`
  a `Esc`; výchozí vazby jsou `Alt+M`, `Alt+R` a `Alt+V` a jsou
  konfigurovatelné bez F1–F10.
- **Důvod:** Přesné cesty odstraňují riziko záměny Non-UTF-8 názvů dřív, než
  přijdou destruktivní operace. Standardní `regex` je lépe testovatelný než
  vlastní engine a jeho přidání je konkrétní požadavek funkce 036.
- **Důsledky:** `PanelEntry` musí mít vždy přesnou cestu; testovací pomocníci
  ji odvozují z názvu. Hledání a výběr používají zobrazený název, takže
  non-UTF-8 název se pro účely vzoru chová jako jeho lossy podoba; operace
  samotné používají `PathBuf`. Nová závislost `regex` 1.x je v pracovním
  prostoru zdůvodněná a testovaná.
- **Ověření:** Testy `selection.rs` (masky `*`/`?`, case-insensitive regex,
  prázdný a neplatný vzor, editace dialogu), `panel.rs` (výběr jen viditelných
  položek, respektování filtru, inverze se zachováním skrytých značek),
  `app.rs` (dialog, aplikace masky, neplatný regex bez změny značek,
  case-insensitive regex, zrušení, inverze, modalita vůči akcím a myši)
  a `ui.rs` (vykreslení dialogu a chyby). Manuální pty test ověřil masku
  `*.txt` (2 označené) a inverzi bez chyby.

## ADR-026 — Vytváření adresářů a souborů bez přepsání a s fokusem na novou položku

- **Datum:** 2026-12-16
- **Stav:** přijato
- **Kontext:** Funkce 026 a 027 potřebují zapsat do souborového systému, ale
  `App` je záměrně nezávislý na backendu (ADR-024). Zároveň musí platit
  pravidlo z `AGENTS.md`, že se nikdy nic tiše nepřepíše. Uživatel zadává
  název v dialogu, takže hrozí cesty s `/`, NUL nebo záměna s `.`/`..`.
- **Rozhodnutí:** Core vystavuje `validate_entry_name` pracující nad bajty
  `OsStr`; prázdný název, `.`, `..`, `/` a NUL odmítne ještě před zápisem
  a non-UTF-8 název jinak propustí beze změny. `FileBackend` rozšiřuje
  rozhraní o `create_dir(parent, name)` a `create_file(parent, name)`.
  `LocalBackend` používá `fs::create_dir` a
  `OpenOptions::create_new(true)`; existence cíle je vynucena jádrem OS, takže
  ani časová prodleva mezi validací a zápisem nic nepřepíše. TUI dialog
  pouze validuje syntaxi názvu a sestaví `CreateRequest`; event loop provede
  backendový call a vrátí výsledek. Při chybě zůstane dialog otevřený s cestou
  a důvodem, při úspěchu se zavře, panel se obnoví a `Panel` dostane
  `pending_focus` na přesnou cestu nové položky. Fokus se aplikuje po
  načtení výpisu jen tehdy, když je položka viditelná podle filtru a skrytých
  souborů. Vazby jsou `Ctrl+N` (soubor) a `Alt+N` (adresář), obě
  konfigurovatelné bez F1–F10.
- **Důvod:** Validace v core chrání i budoucí backendy a operace, ne jen
  jeden dialog. Create-new sémantika je jediná bezpečná varianta pro
  požadavek „nikdy tiše nepřepiš“. Oddělení požadavku od provedení zachovává
  testovatelnost `App` bez terminálu a bez skutečných souborů.
- **Důsledky:** `FileBackend` má dvě nové povinné metody; každý další backend
  je musí implementovat nebo vrátit `Unsupported`, nesmí předstírat úspěch.
  `Panel` nově drží `pending_focus`, který přežije výměnu výpisu, ale při
  neviditelné položce se zahodí. Vytvořená položka se zobrazí až po novém
  výpisu, protože `App` nevytváří metadata odhadem. Pozitivní oznámení
  o vytvoření zůstává ve stavovém řádku i po obnovení panelu, protože obnova
  s fokusem nemaže oznámení (na rozdíl od běžného refresh).
- **Ověření:** Core testy validace včetně non-UTF-8 a NUL; `fs-local` testy
  úspěchu, existujícího cíle bez přepsání obsahu, neplatných názvů bez
  zápisu a chybějících práv; TUI testy dialogu, požadavku, neplatného
  a existujícího cíle, oprávnění, zrušení, modality, fokusu a vykreslení.
  Manuální pty test vytvořil soubor i adresář, ověřil zamítnutí duplicitního
  názvu, nezměněný obsah existujícího souboru a čistý konec.

## ADR-027 — Přejmenování a kopírování s potvrzenou kolizí a atomickou instalací

- **Datum:** 2026-12-17
- **Stav:** přijato
- **Kontext:** E2-T05 a E2-T06 potřebují měnit soubory a adresáře bez
  tichého přepsání a bez poškození cíle při selhání. Specifikace vyžaduje
  u kopie dočasný soubor ve stejné cílové složce s atomickým přejmenováním
  a zachování symlinků, práv a časů při rekurzi. `App` zůstává bez přístupu
  k souborovému systému (ADR-024, ADR-026), takže validace dialogu nesmí
  předstírat existenci cíle.
- **Rozhodnutí:** `FileBackend` dostává `copy(source, parent, name, replace)`;
  `LocalBackend` ji implementuje v `fs-local/src/copy.rs`. Běžný soubor se
  kopíruje do jednoznačného dočasného souboru (`create_new`) v cílové
  složce, adresář do dočasného stromu a symlink se vytvoří jako symlink
  s přesným cílem (`read_link` + `symlink`, nikdy se nečte jeho cíl).
  Po dokončení se dočasný výsledek nainstaluje atomicky: bez potvrzení
  přes `renameat2(RENAME_NOREPLACE)`, po potvrzení přes `rename`. Rekurze
  zachovává strukturu, práva a časy (soubory i adresáře); kopie adresáře
  do sebe nebo do svého potomka se odmítne před zápisem, včetně cest přes
  symlinky (kanonická kontrola). Při chybě se dočasný soubor/strom uklidí
  a existující cíl zůstane nedotčen; nahrazení adresáře přesune původní cíl
  nejprve bezpečně stranou a při selhání jej vrátí. TUI používá `RenameDialog`
  / `CopyDialog` nad `RenameRequest` / `CopyRequest` (přesná cesta + `OsString`
  název). Kolize otevře `ConfirmDialog` s přesnou cílovou cestou; `Esc`
  potvrzení zruší bez jakékoli změny, `Enter` nastaví `replace = true`.
  Výchozí vazby jsou `Ctrl+R` pro přejmenování a `Alt+D` pro kopii,
  konfigurovatelné v TOML.
- **Důvod:** Jediná cesta k cíli vede přes atomické přejmenování, takže
  přerušení nebo chyba nemůže zanechat rozpracovaný cílový soubor. Potvrzení
  s přesnou cestou brání tichému přepsání a zároveň drží `App` testovatelný
  bez terminálu a bez souborového systému. Kopie symlinku jako symlinku
  zachovává sémantiku odkazu i pro přerušené odkazy.
- **Důsledky:** `FileBackend` má novou povinnou metodu `copy`; další backends
  ji musí implementovat nebo poctivě vrátit `Unsupported`. Kopie je v etapě 2
  synchronní (dlouhé přenosy dostane fronta etapy 7). Vlastnictví souborů
  (`chown`) se nekopíruje a časy symlinku se nezachovávají; zachovávají se
  práva a časy běžných souborů a adresářů. Dočasné názvy začínají
  `.rcommander_copy_tmp_` a při úspěchu ani chybě nezůstávají.
- **Ověření:** Testy `rcommander-fs-local` (soubor s právy a časy, kolize
  bez přepsání, potvrzené přepsání, rekurzivní adresář se symlinkem, kopie
  symlinku včetně přerušeného, zákaz kopie do sebe včetně vnořeného
  podadresáře, chybějící zdroj, neplatné názvy, chyba během kopie adresáře
  i souboru s úklidem dočasných dat, nahrazení adresáře bez sloučení,
  non-UTF-8 názvy); testy `rcommander-tui` (dialog, požadavek, neplatný
  název, kolize, odmítnutí, potvrzené přepsání, chyba oprávnění, modalita,
  fokus, vykreslení dialogů a potvrzení, event loop s `LocalBackend`);
  testy `rcommander-config` (vazby `Ctrl+R`/`Alt+D`, počet vazeb, příklad
  konfigurace).

## ADR-028 — Přesun s atomickým rename a ověřenou kopií přes souborové systémy

- **Datum:** 2026-12-17
- **Stav:** přijato
- **Kontext:** E2-T07 (funkce 024, 049) musí přesunout soubor i celý adresář
  bez tichého přepsání a bez ztráty dat. V rámci jednoho souborového systému
  stačí atomický rename; mezi systémy rename selže (`EXDEV`) a je nutné
  nejprve vytvořit úplnou kopii, ověřit ji a teprve potom odstranit zdroj.
  Přesun v dvoupanelovém správci má přirozený cíl v adresáři druhého panelu,
  `App` však zůstává čistý stav bez souborového systému (ADR-024, ADR-027).
- **Rozhodnutí:** `FileBackend` dostává `move_entry(source, parent, name,
  replace)`. Core v `operation.rs` drží čistou funkci
  `move_with_copy_fallback(rename, copy, verify, remove)`, která zaručuje
  pořadí kroků a testuje, že selhání rename, copy ani verify k odstranění
  zdroje nikdy nedojde. `LocalBackend` ji používá v
  `fs-local/src/move_entry.rs`: před zápisem validuje název, odmítne stejný
  zdroj a cíl (i stejnou entitu přes jiné jméno/hardlink), kolizi bez
  `replace` a přesun adresáře do sebe nebo potomka včetně symlinkových aliasů
  (kanonická kontrola). Stejný systém použije `renameat2(RENAME_NOREPLACE)`
  bez potvrzení a `fs::rename` po potvrzení; `EXDEV` spustí kopii existujícím
  bezpečným `copy_entry`, rekurzivní ověření stromu (jména, typy, velikosti
  souborů, cíle symlinků) a `remove_tree` zdroje bez následování symlinků.
  TUI `MoveRequest`/`MoveConfirmation` přesouvají aktuální položku aktivního
  panelu do adresáře druhého panelu; event loop volá `move_entry`, kolize
  otevře `ConfirmDialog` s přesnou cílovou cestou, `Esc` nic nezmění a úspěch
  vyžádá výpis obou panelů s fokusem na výsledek v cílovém panelu. Výchozí
  vazba je `Alt+P`, konfigurovatelná v `[keybindings]` jako `move` bez
  F1–F10.
- **Důvod:** Oddělení pořadí operací do core umožňuje dokázat invariant
  „zdroj se odstraní až po ověření“ nezávisle na systému a backendu. Stejná
  souborová složka cíle a zdroje pro kopii zaručuje, že instalace cíle může
  být atomická a že selhání nechá zdroj i původní cíl nedotčené. Přesun bez
  dialogu názvu odpovídá dvoupanelovému modelu a minimalizuje počet kroků.
- **Důsledky:** `FileBackend` má novou povinnou metodu `move_entry`; další
  backendy ji musí implementovat nebo poctivě vrátit `Unsupported`. Přesun
  je v etapě 2 synchronní v event loopu (dlouhé přenosy dostane fronta
  etapy 7). Ověření kopie kontroluje strukturu, typy, velikosti a symlinky,
  neporovnává bajty obsahu (ten zapsal `io::copy`, které při chybě skončí
  chybou). Selhání odstranění zdroje po úspěšné ověřené kopii se ohlásí
  chybou; zdroj ani cíl se v takovém případě automaticky nemažou. Přesun
  adresáře s potvrzeným nahrazením cílového adresáře používá stejný
  bezpečný mechanismus instalace jako kopie.
- **Ověření:** Testy `rcommander-core` (pořadí rename/copy/verify/remove,
  chyba rename nezastaví kopii omylem, chyba copy ani verify neodstraní
  zdroj, chyba odstranění se ohlásí); testy `rcommander-fs-local` (rename
  souboru i adresáře v jednom systému, rekurzivní obsah a symlinky, kolize
  bez přepsání i potvrzené přepsání, zákaz přesunu adresáře do sebe včetně
  symlinkového aliasu, stejná entita pod jiným jménem, neplatné názvy
  a chybějící zdroj, non-UTF-8 název, přesun souboru i stromu mezi `/tmp`
  a `/dev/shm` s ověřením práv a úklidu dočasných dat, chyba kopie speciálního
  souboru se zachováním zdroje); testy `rcommander-tui` (požadavek z levého
  i pravého panelu, prázdný panel, stejná cesta, adresář do sebe, potvrzení
  kolize, odmítnutí bez změny, potvrzené nahrazení, refresh obou panelů
  a fokus cíle, chyba oprávnění, modalita, vymezení přes `LocalBackend`
  včetně symlinkového aliasu); testy `rcommander-config` (vazba `Alt+P`,
  konflikt s názvem pole `keybindings.move`, příklad konfigurace).

## ADR-029 — Trvalé mazání s přesným potvrzením a zastavením při první chybě

- **Datum:** 2026-12-17
- **Stav:** přijato
- **Kontext:** E2-T08 (funkce 030, 032) přidává trvalé mazání souborů
  i neprázdných adresářů. `SPEC.md` §6 vyžaduje vždy potvrzení počtu položek
  a přesného cíle, výslovné zvýraznění rekurzivního mazání a trvalost bez koše
  a bez Undo. Rekurzivní mazání nesmí následovat symlinky mimo mazaný strom
  a selhání uprostřed dávky nesmí tiše pokračovat dalšími položkami.
- **Rozhodnutí:** `FileBackend` dostává `remove_entry(path, recursive)`.
  `LocalBackend` nejprve odmítne cesty bez běžného koncového komponentu
  (prázdnou cestu, `/`, `.`, `..`) ještě před zásahem; přes `symlink_metadata`
  rozliší adresář od souboru či symlinku. Symlink se odstraňuje jen sám
  (`remove_file` bez následování cíle); adresář vyžaduje `recursive = true`,
  jinak backend vrátí `Refused` bez změny. Rekurzivní mazání používá
  `remove_tree`, který čte adresář přes `symlink_metadata` a každý symlink
  odstraní jen jako odkaz; chyby jsou `CoreError::Io` s přesnou cestou.
  Core v `operation.rs` drží čistou funkci `remove_in_order(targets, remove)`,
  která položky maže v pořadí, vrací počet smazaných a při první chybě
  okamžitě skončí, takže pozdější položky zůstanou nedotčené.
  TUI přidává akci `Action::Delete` s výchozí vazbou `Delete`
  (konfigurovatelnou jako `keybindings.delete`, bez F1–F10), která je
  dostupná i z příkazové palety. Označené položky mají přednost před aktuální
  položkou; cíle seřadí podle přesné `PathBuf` cesty, prázdný panel jen
  oznámí, že není co mazat. `DeleteDialog` nese počet, přesné cíle a příznak
  rekurze; render používá varovný styl (`Theme::danger_style()` – tučně
  červeně, při `NO_COLOR` tučně), vypíše „Permanently delete N item(s)“,
  přesné cesty, výslovné upozornění „No trash and no Undo are available.“
  a při adresáři zvýrazněný řádek `RECURSIVE DELETE`. Potvrzení `Enter`
  vytvoří `DeleteRequest`; `run_pending_delete` zavolá `remove_in_order`
  s backendem. `Esc`, zrušení i `Ctrl+C` při otevřeném dialogu nic nesmažou
  (`Ctrl+C` ukončí aplikaci před modálním zpracováním). Potvrzení je vždy
  vynucené podle `SPEC.md` §6 i při `general.confirm_delete = false`; pole
  zůstává ve schématu kvůli zpětné kompatibilitě, ale nemůže bezpečnost
  vypnout. Po úspěchu i chybě se panel obnoví; úspěch ohlásí počet (u jedné
  položky přesnou cestu), chyba cestu selhání a že zbývající položky nebyly
  smazány. Žádný koš ani Undo krok neexistuje.
- **Důvod:** Kontrola koncového komponentu a symlinků chrání před omylem
  smazaným kořenem nebo cílem odkazu. Zastavení při první chybě nechává
  uživateli přesný obraz stavu a přesnou cestu k nápravě; čistá orchestrátorka
  v core umožňuje tento invariant testovat bez souborového systému. Vždy
  vynucené potvrzení odpovídá doslovnému požadavku specifikace a zabraňuje
  tichému vypnutí bezpečnostní pojistky konfigurací.
- **Důsledky:** `FileBackend` má novou povinnou metodu `remove_entry`; každý
  další backend ji musí implementovat nebo poctivě vrátit `Unsupported`.
  Rekurzivní mazání je v etapě 2 synchronní v event loopu (dlouhé operace
  dostane fronta etapy 7). Při selhání uvnitř stromu mohou být již dříve
  smazané položky nenávratně pryč; chyba však nese přesnou cestu a další cíle
  dávky se nemažou. `general.confirm_delete = false` se přijímá kvůli
  kompatibilitě schématu, ale nemá bezpečnostní účinek.
- **Ověření:** Testy `rcommander-core` (`remove_in_order`: pořadí a počet,
  zastavení při první chybě bez dotčení dalších položek, prázdný seznam);
  testy `rcommander-fs-local` (soubor, neprázdný adresář jen s rekurzí,
  symlinky bez následování cíle, odmítnutí `/`, `.`, `..` a prázdné cesty,
  chybějící cíl s cestou, chyba oprávnění s přesnou cestou, non-UTF-8 název);
  testy `rcommander-tui` (dialog, potvrzení, zvýrazněné rekurzivní varování,
  označené položky, prázdný panel, zrušení, `Esc`, `Ctrl+C`, úspěch, refresh,
  chyba uprostřed dávky se zastavením, vynucené potvrzení při
  `confirm_delete = false`, modalita, vykreslení); testy `rcommander-config`
  (vazba `Delete`, konflikt s polem `keybindings.delete`, příklad konfigurace,
  počet vazeb).

## ADR-030 — Symbolické a pevné odkazy s výslovným potvrzením přerušeného cíle

- **Datum:** 2026-12-17
- **Stav:** přijato
- **Kontext:** E2-T09 (funkce 041, 042) přidává vytvoření symbolického
  a pevného odkazu. Symbolický odkaz může být relativní i absolutní, nesmí
  ale tiše přepsat existující cestu a přerušený odkaz smí vzniknout jen po
  výslovném potvrzení. Pevný odkaz nesmí mířit na adresář a přechod mezi
  souborovými systémy musí selhat s jasnou chybou. TUI nesmí používat F1–F10
  výchozí vazby a obě akce musí být konfigurovatelné a dostupné z palety.
- **Rozhodnutí:** `FileBackend` dostává dvě povinné metody:
  `create_symlink(target, parent, name, allow_dangling)` a
  `create_hardlink(source, parent, name)`. Obě nejprve ověří název přes
  `validate_entry_name` a existující cíl odmítnou přes `AlreadyExists` před
  i při samotném systémovém volání (symlink i hardlink nikdy nepřepíšou
  existující položku, včetně přerušeného symlinku). `create_symlink` uloží
  `target` beze změny (relativní i absolutní); pokud `allow_dangling` není
  `true`, ověří existenci cíle relativně k cílovému adresáři a při
  `NotFound` vrátí typovanou chybu `CoreError::DanglingSymlink { target }`.
  `create_hardlink` načte `symlink_metadata(source)`, adresář odmítne
  `CoreError::Refused` s cestou a `CrossesDevices` přeloží na `Refused`
  s oběma cestami. TUI přidává `Action::Symlink` (výchozí `Ctrl+L`) a
  `Action::Hardlink` (výchozí `Alt+L`), obě konfigurovatelné v
  `[keybindings]` jako `symlink` a `hardlink` a automaticky zařazené do
  palety. `LinkDialog` pro symbolický odkaz obsahuje pole cíle a názvu
  (přepínání `Tab`/`BackTab`, `Enter` potvrzení, `Esc` zrušení); pro pevný
  odkaz drží přesnou `PathBuf` vybrané položky a ptá se jen na název.
  `LinkRequest` nese druh, cíl, cílový adresář, `OsString` název a příznak
  `allow_dangling`; `run_pending_link` zavolá backend. `DanglingSymlink` bez
  potvrzení otevře `ConfirmDialog` s přesnou chybějící cestou a cílovou
  cestou odkazu; teprve `Enter` jej zopakuje s `allow_dangling = true`,
  `Esc` vrátí dialog s hláškou, že se nic nevytvořilo. Ostatní chyby
  zůstanou v dialogu s přesnou cestou. Úspěch dialog zavře, vyžádá výpis
  panelu a zaměří nový odkaz.
- **Důvod:** Atomické create-new systémové volání chrání uživatelská data
  i při souběhu; typovaná `DanglingSymlink` umožňuje oddělit bezpečnostní
  potvrzení od ostatních chyb bez zkoumání textu chyby. Přenos relativního
  cíle beze změny zachovává jeho význam vůči adresáři odkazu. Pevný odkaz
  nekopíruje data, proto musí být adresář i jiný souborový systém odmítnut
  ještě před vznikem odkazu.
- **Důsledky:** `FileBackend` má dvě nové povinné metody; každý další
  backend je musí implementovat nebo poctivě vrátit `Unsupported`. Vytvoření
  odkazu je v etapě 2 synchronní v event loopu. Přerušený symlink vzniká
  jen po potvrzení; pokud cíl mezitím zmizí, není to tajně obejito. Dialog
  pevného odkazu pracuje s vybranou položkou aktivního panelu; bez výběru
  pouze oznámí, že není co linkovat.
- **Ověření:** Testy `rcommander-core` (`DanglingSymlink` a jeho zpráva);
  testy `rcommander-fs-local` (relativní i absolutní symlink, existující
  cíl včetně přerušeného odkazu, přerušený cíl s `allow_dangling`
  `false`/`true`, neplatné názvy a prázdný cíl bez zápisu, chyba oprávnění
  s přesnou cestou, pevný odkaz se stejným inode a `nlink`, odmítnutí
  adresáře před zápisem, existující cíl bez přepsání, chybějící zdroj,
  `EXDEV` mezi `/tmp` a `/dev/shm` s přesnou chybou, non-UTF-8 názvy);
  testy `rcommander-tui` (dialog obou druhů, přepínání polí, validace,
  chybějící položka, existující cíl, potvrzení přerušeného odkazu a jeho
  zrušení, úspěch s refreshem a fokusem, modalita, vykreslení, celý průchod
  přes `LocalBackend` včetně oprávnění a zrušení bez zápisu); testy
  `rcommander-config` (akce `Symlink`/`Hardlink`, vazby `Ctrl+L`/`Alt+L`,
  konflikty s názvy polí, počet 31 vazeb a klíče v `config.example.toml`).

## ADR-031 — Otevírání přes GIO, externí editor a potvrzené spuštění

- **Kontext:** Etapa 2 vyžaduje Enter na běžném souboru otevřít systémovou
  asociací přes `gio open` (funkce 202), konfigurovatelný externí editor
  (funkce 132/157) a spustitelný soubor nikdy nespustit automaticky.
- **Rozhodnutí:** Spouštění procesů je oddělené od čistého stavu TUI.
  `App` vydá `OpenRequest { kind, path }` a event loop jej předá trait
  `FileLauncher`; implementace `Launcher` v `crates/app/src/launch.rs`
  používá výhradně `Command::new(program).args(...)` bez shellu.
  - `gio open` se volá s argumenty `open`, `--`, cesta; spustitelný soubor
    (po `fs::metadata`, tedy i přes symlink) je odmítnut ještě před spuštěním.
  - Editor je program + argumenty; `{path}` se nahradí přesně jednou nad
    bajty `OsStr`, takže non-UTF-8 cesta zůstane přesná a `{path}` se nikdy
    nevyhodnocuje v programu.
  - `Action::Run` (`Alt+Enter`) je oddělená akce s potvrzovacím dialogem;
    spouští jen pravidelný soubor s execute bitem.
  - Interaktivní editor a spuštění programu uvolní terminál (`ratatui::restore`)
    a po skončení jej znovu inicializují.
  - Konfigurace keymapy: explicitní hodnoty z `[keybindings]` mají přednost
    před volitelnými výchozími vazbami jiných akcí; mandatorní minimum
    z `SPEC.md` §5 (Tab, Enter, šipky, Space, Backspace, Esc) zůstává
    rezervované. Tím se řeší i dřívější konflikt `cycle_sort` vs `chown`
    a nově se skutečně aplikují i `copy_name`, `copy_path`, `copy_marked`,
    `chmod`, `chown`, `edit` a `run`. Výchozí `copy_name`/`copy_path`/
    `copy_marked` byly posunuty na `Alt+Shift+C/P/M`, protože `Alt+C` patří
    konfiguračnímu dialogu a `Alt+M` výběru maskou.
- **Důvod:** TUI zůstává testovatelné bez terminálu a bez procesů; veškeré
  nebezpečné spuštění je soustředěné v jedné testované vrstvě. Explicitní
  přednost konfigurace odpovídá očekávání uživatele a zachovává ochranu
  povinných kláves.
- **Důsledky:** `crates/tui/src/lib.rs::run` přijímá `&mut dyn FileLauncher`,
  binárka sestavuje `Launcher` z konfigurace. Odmítnutý spustitelný soubor
  dostane poctivé oznámení místo tichého spuštění. Non-UTF-8 cesta je předána
  bez ztráty dat. Chyby spouštění se zobrazí jako oznámení, ne pád.
- **Ověření:** `crates/app/src/launch.rs` testuje falešné `gio`/editor
  skripty v izolovaných `TempDir` (argumenty, mezery a metaznaky, nenulový
  exit, chybějící program, přesně jedno `{path}`, non-UTF-8 cesta, odmítnutí
  spustitelného souboru a relativní/NUL/prázdné cesty, potvrzené `Run`);
  `crates/tui/src/app.rs` testuje `OpenRequest`, Enter na spustitelném
  souboru, Edit a potvrzení/zrušení Run; `crates/config` testuje override
  výchozích vazeb a nové akce.

## ADR-032 — Hromadné přejmenování, dvoufázový plán a Undo dávky

- **Kontext:** Etapa 3 vyžaduje hromadné přejmenování s živým náhledem,
  řetězením pravidel, detekcí kolizí/duplicit/neplatných názvů, bezpečným
  provedením včetně cyklů A ↔ B a Undo dávky (funkce 051–057, 059–065,
  070–072). Funkce 058 (regex) ani 066–069 se neimplementují.
- **Rozhodnutí:** Logika je oddělená do čistého crate `rcommander-rename` bez
  terminálu a I/O:
  - `Rule` pokrývá prefix, suffix, číslování (`start,width`, bez zkrácení
    delších čísel), nahrazení a odstranění podřetězce, velikost písmen,
    odstranění diakritiky přes `unicode-normalization` (NFD + explicitní
    mapování `ł/đ/ø/æ/œ/ß/þ/ð`), mezery → pomlčky, odstranění řídicích a
    nepřenosných znaků, změnu přípony a datum z času změny v UTC.
  - Formát data podporuje jen explicitní tokeny `%Y %m %d %H %M %S %%`;
    neznámý token nebo chybějící čas změny je chyba, ne tiché vynechání.
    Kalendářní převod je vlastní (bez nové závislosti na `chrono`).
  - Prefix, suffix, číslo a datum mění jen stem před příponou; nahrazení,
    odstranění a změny písmen/diakritiky pracují na celém názvu.
  - `build_plan` přijímá kandidáty (jméno + čas změny) a všechny existující
    názvy v adresáři. Non-UTF-8 vstup, neplatné názvy (prázdný, `.`, `..`,
    `/`, NUL, řídicí znaky), duplicity cílových jmen a kolize s existující
    nebo nezměněnou položkou plán odmítnou. Cíl, který je zdrojem jiné měněné
    položky, je povolený; každá měněná položka jde vždy přes unikátní
    `.rcommander-rename-tmp-N` (source → temp → target).
  - `execute_plan` volá backend vždy s `replace == false`. Při selhání kroku
    vrátí dokončené kroky v opačném pořadí, pokusí se obnovit všechny
    dosažitelné položky a vrátí selhaný krok, případné problémy obnovy a
    přesný stav každé měněné položky (`original`, `target`, `current`,
    `restored`).
  - `Journal` nově nese `BatchRenameRecord { directory, changes }`; úspěch
    dávky jej uloží, selhání nebo trvalé mazání journal vyčistí a nová
    jednoúčelová operace předchozí dávku nahradí. Undo načte aktuální výpis
    adresáře, sestaví opačný plán přes `build_undo_plan` a při kolizi s cizí
    položkou odmítne s přesnou cestou a journal ponechá pro pozdější pokus.
  - TUI dialog `BatchRenameDialog` je čistý stav: pravidla se přidávají z
    nabídky, upravují, mažou a řadí (`u`/`j`), náhled se počítá při každém
    překreslení. `Ctrl+Shift+R` otevře dialog nad označenými položkami
    seřazenými jako v panelu (jinak nad aktuální); `Ctrl+Z` spustí Undo.
- **Důvod:** Dvoufázový plán s výhradně `replace == false` chrání data i při
  souběhu a umožňuje bezpečně řešit výměny názvů. Oddělení čistého enginu od
  backendu dovoluje testovat všechny chybové stavy bez terminálu. Vlastní UTC
  formátování nepřidává další závislost a je deterministické v testech.
- **Důsledky:** Hromadné přejmenování je v etapě 3 synchronní v event loopu
  (dlouhé operace patří do fronty etapy 7). Non-UTF-8 názvy lze dál
  přejmenovat jednotlivě přes `Ctrl+R`, ale pravidla hromadné dávky je
  odmítnou s přesnou položkou. Regrese: `crates/config` získalo akce
  `BatchRename`/`Undo` a výchozí vazby `Ctrl+Shift+R`/`Ctrl+Z`.
- **Ověření:** Testy `rcommander-rename` pokrývají každé pravidlo, řetězení,
  diakritiku včetně scénáře 4, číslování s nulami, datum a chybové vstupy,
  náhled, cyklus A ↔ B, řetěz A → B → C, kolize, duplicity, neplatné a
  non-UTF-8 názvy, provedení přes `TempDir`, chybu v první i druhé fázi,
  částečnou obnovu a Undo. Testy `rcommander-core` ověřují batch record v
  journalu. Testy `rcommander-tui` ověřují ovládání dialogu, živý náhled,
  blokování kolizí, provedení scénáře 4 přes `LocalBackend`, Undo včetně
  kolize a opakování, přesné hlášení stavu po selhání, vymazání journalu po
  trvalém mazání a vykreslení dialogu. Testy `rcommander-config` ověřují nové
  akce, vazby a `config.example.toml`.


## ADR-033 — Vyhledávací engine a volitelné rg/fd

- **Kontext:** Etapa 4 potřebuje rychlé i rekurzivní hledání s filtry podle
  názvu, masky, obsahu, regexu, velikosti, data a přípony (funkce 073–081)
  a volitelnou integraci `ripgrep`/`fd` (088, 089) bez blokování a bez
  shellové interpolace.
- **Rozhodnutí:** `rcommander-search` obsahuje čistý interní engine:
  - průchod adresářem je deterministický (řazení podle raw bajtů jmen),
    symbolické odkazy nikdy nerekurzuje, skryté položky zahrne jen na
    vyžádání a chyby jednotlivých položek sbírá s přesnou cestou do
    `SearchReport.errors`;
  - názvy, masky (`*`, `?`) a obsah se porovnávají case-insensitive,
    regex se kompiluje case-insensitive a cílí na název nebo obsah;
  - filtry typu/obsahu/velikosti/data/přípony uvažují jen regulérní soubory;
    velikost a čas mají včetně obou mezí; prázdné/rozporné filtry jsou
    `InvalidQuery` a neplatný regex `InvalidPattern`;
  - obsah se skenuje po řádcích (max. 1 MiB na řádek), prvních 8192 bajtů
    s NUL znamená binární soubor (přeskočen a započítán), shoda nese 1-based
    číslo řádku a zkrácený úryvek;
  - limit `max_results` zastaví průchod až při dalším nalezeném výsledku
    a nastaví `truncated`; `Some(0)` je odmítnuto;
  - `ExternalTools` je vypnuté (`None`) nebo obsahuje přesný program;
    `rg` dostane `--ignore-case --files-with-matches --null --no-config
    --no-ignore` a případně `--hidden`/`--max-depth 1`, `fd` dostane
    `--print0 --no-ignore --absolute-path --search-path`; oba se spouštějí
    jen přes `Command` bez shellu a jejich kandidáti se znovu ověří interním
    filtrem (včetně hloubky); chybějící program je `ToolUnavailable`, selhání
    `ToolFailed`, `rg` exit 1 znamená prázdný výsledek.
- **Důvod:** Interní engine pokrývá všechny kombinace filtrů a bezpečnostní
  pravidla konzistentně; externí nástroje jen zrychlují hledání kandidátů,
  takže nemohou změnit sémantiku výsledků. Explicitní chyba při zapnutém
  chybějícím nástroji odpovídá pravidlu neohlásit tichý fallback.
- **Důsledky:** Crate nepotřebuje novou závislost (`regex` a `rustix` jsou
  již ve workspace). Externí nástroje vyžadují skutečné cesty nebo názvy
  v `PATH`; testy používají falešné skripty v `TempDir`. Pozdější TUI vrstva
  použije stejné `SearchOptions` a `ExternalTools`.
- **Ověření:** 23 testů v `crates/search` pokrývá všechny filtry a jejich
  kombinace, rekurzi, skryté položky, symlinkový cyklus, binární data, limit,
  chyby s přesnou cestou, non-UTF-8 jména i argumenty a chybové stavy
  falešných `fd`/`rg`.

## ADR-034 — Audit stavu, pravdivé vedení dokumentace a pořadí etap

- **Datum:** 2026-12-19
- **Stav:** přijato (rozhodnutí uživatele)
- **Kontext:** Předchozí session zanechala v `TASKS.md`/`PROGRESS.md` falešná
  `DONE`, zduplikované sekce a vymyšlené E4/E5/E6 členění; několik commitů
  tvrdilo dokončení funkcí, které v kódu nebyly. Necommitnuté změny
  `QuickPreview` byly syntakticky rozbité a `cargo check` selhávalo.
- **Rozhodnutí:**
  - `SPEC.md` je jediný zdroj pravdy pro rozsah i pořadí etap; rozsah zůstává
    celý produkt bez zužování.
  - `TASKS.md` a `PROGRESS.md` byly přepsány podle skutečného stavu kódu;
    falešná `DONE` a vymyšlené sekce byly odstraněny. Za `DONE` se považuje
    jen úkol s doloženými testy/ověřením.
  - Pořadí etap je 4 (vyhledávání a metadata) → 5 (archivy) → 6 (vzdálené
    systémy) → 7 (fronty a synchronizace) → 8 (Linux integrace) → 9
    (stabilizace). Uživatel schvaluje vždy celou etapu, nikoli jednotlivé
    úkoly uvnitř ní; po dokončení etapy se zastaví a vyžádá schválení další.
  - Rozpracované změny `QuickPreview` byly zazálohovány mimo repozitář
    (`/tmp/opencode/rcommander-wip-20261219/worktree.patch`) a vráceny
    ze stromu; historie se nepřepisuje, pouze se přidávají opravné commity.
  - Prototyp v `crates/archive` se nepovažuje za hotovou etapu 5 a bude
    v etapě 5 přezkoumán, opraven nebo nahrazen podle `SPEC.md`.
- **Důsledky:** Dokumentace už nesmí tvrdit neověřené výsledky. Pro lokální
  ověření chybí `cargo-fmt` a `cargo-clippy`; přesné výsledky a omezení jsou
  v `PROGRESS.md`. Nové závislosti a technická rozhodnutí etap 4–9 budou
  zapisována jako další ADR.

## ADR-035 — Rychlý náhled a velikosti adresářů v TUI na pozadí

- **Datum:** 2026-12-19
- **Stav:** přijato
- **Kontext:** `Action::QuickPreview` (015) musí zobrazit textový nebo
  metadatový náhled v druhém panelu bez interního prohlížeče, obrázků či PDF.
  Velikosti adresářů (193) nesmí blokovat vykreslování ani vstup a musí se
  propsat do panelů i po opětovném načtení adresáře.
- **Rozhodnutí:**
  - `App` drží `QuickPreview { source_panel, target_panel, path, preview }`;
    cílový panel je vždy `active.other()`. Náhled staví synchronně
    `preview_path` s bezpečnými limity (`PreviewOptions::default()`), takže
    binární/PDF obsah skončí jako metadata bez zobrazení bajtů. Chyby nesou
    přesnou cestu.
  - Druhý stisk `QuickPreview` nebo `Cancel`/`Esc` náhled zavře; jiná akce
    náhled nejprve zavře a pak se provede, aby panel nikdy neukazoval starou
    položku. Zavření náhledu nikdy neukončí aplikaci.
  - Worker velikostí (`spawn_directory_sizes`) je řízen event loopem: nejvýše
    jedna dávka běží, `try_recv` se volá neblokujícím způsobem před každým
    vykreslením a `event::poll` s 50 ms timeoutem udržuje UI responzivní.
    Již změřené cesty se nezařazují znovu; naměřené hodnoty se ukládají v
    `App::directory_sizes` a při dalším `apply_listing` se znovu použijí.
  - Selhání workeru se hlásí v notice s přesnou cestou (`describe_update`),
    ne tichým fallbackem na surovou metadata adresáře.
- **Důsledky:** Náhled je jen pro čtení a nevykresluje Markdown/JSON ani
  obrázky; dlouhé řádky se zkracují a chybová zpráva se zalamuje. Velikosti
  adresářů se aktualizují asynchronně; pokud se obsah adresáře změní, nový
  výpočet proběhne po dalším načtení, kde cesta ještě nemá uloženou hodnotu
  (u již změřené cesty zůstává starší výsledek do restartu/obnovy).
- **Ověření:** Testy `rcommander-tui` pokrývají náhled textu, binárky a chyby
  ve vykreslení, zavření `Esc`, přepínání, zachování značek po výběru regexem,
  aplikaci velikostí a jejich přežití relistingu i chybovou hlášku s cestou.

## ADR-036 — Lokální nástrojové kontroly a vyčištění Clippy

- **Datum:** 2026-12-19
- **Stav:** přijato
- **Kontext:** V prostředí chyběly `cargo-fmt` a `cargo-clippy`, takže
  povinné kontroly nebylo možné spustit. Po jejich doplnění odhalily
  `clippy -D warnings` skutečné nálezy v etapě 4 (`let_and_return`,
  `manual_range_contains`, `large_enum_variant`) a řadu varování v prototypu
  `rcommander-archive`, který je zatím bez testů.
- **Rozhodnutí:**
  - chybějící nástroje (`rustfmt`/`cargo-fmt`, `clippy`/`cargo-clippy`, `rg`,
    `fd`, `7z`/`7zz`, `unrar`/`unrar-free`) byly bez rootu rozbaleny z Ubuntu
    balíčků do `~/.local` (`~/.local/bin` je v `PATH`);
  - `SearchRequest::Search.options` je `Box<SearchOptions>`, aby varianta
    nezvětšovala velikost enumu; volající používají `Box::new(...)`;
  - v `rcommander-search` zjednodušen `let_and_return` a v `rcommander-tui`
    použito `RangeInclusive::contains`;
  - v prototypu `rcommander-archive` byly pouze mechanicky odstraněny
    nepoužité importy/proměnné, doplněny `Default` derive a opraveny
    clippy nálezy (formátování sjednotil `cargo fmt --all`). Žádná funkce
    etapy 5 nebyla implementována ani opravena; `create_rar_archive()` a stub
    `archive_walk` zůstávají k řešení v etapě 5.
- **Důsledky:** všechny povinné kontroly (`fmt --check`, `check`, `clippy
  -D warnings`, `test`, `build --release`) nyní procházejí. Lokální instalace
  nástrojů platí pro uživatele `sec` v tomto prostředí a není součástí
  repozitáře.
- **Ověření:** `cargo fmt --all -- --check`, `cargo check --workspace
  --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace` (703 testů) a `cargo build --release` prošly.

## ADR-037 — Archivy: TAR.GZ/TAR.XZ nativně, 7z/RAR přes externí nástroje

- **Datum:** 2026-12-20
- **Stav:** přijato
- **Kontext:** Etapa 5 vyžaduje čtení ZIP (090), TAR (091), TAR.GZ (092),
  TAR.XZ (093), 7z (095) a RAR (096, jen čtení a extrakce), detekci formátu
  podle obsahu (107) a bezpečný model položek. Prototyp uměl jen TAR/ZIP,
  měl stub `archive_walk`, chyběl mu limit celkových dat, symlinková ochrana
  a obsahoval zakázané `create_rar_archive()` a `CreateFormat::Rar`.
- **Rozhodnutí:**
  - Do `rcommander-archive` byly přidány přímé závislosti `flate2` 1.1
    (MIT OR Apache-2.0, `default-features = false`, featury `zlib-rs` pro
    gzip dekodér) a `lzma-rust2` 0.26 (Apache-2.0,
    `default-features = false`, featury `std` a `xz`) pro nativní čtení
    TAR.GZ a TAR.XZ. Obě už byly v `Cargo.lock` jako tranzitivní závislosti
    `zip`, takže nepřibyly žádné nové crates ani TAR.ZST (094 je zakázáno).
  - ZIP/TAR/TAR.GZ/TAR.XZ se čtou nativně; 7z a RAR výhradně přes ověřené
    externí programy `7z` (`7z l -slt -ba --`) a `unrar`
    (`unrar lt -p- --`) spouštěné jako program + argumenty bez shellu a se
    zavřeným stdin. Cíle symlinků 7z se čtou přes `7z x -so --` s limitem
    4096 bajtů. Chybějící program vrací `ExternalProgramNotFound`, selhání
    `ExternalProgramFailed`. Dostupnost se ověřuje platnými invocationy
    `7z i` a `unrar -?`.
  - Detekce formátu (`detect_format`) vychází z magic bytes bez ohledu na
    příponu: ZIP (`PK`), 7z, RAR4/RAR5, gzip/xz obalující TAR (dekomprimuje
    se jen prvních 1024 bajtů), TAR (`ustar` na offsetu 257 nebo prázdné
    nulové bloky). Neznámý obsah vrací `UnsupportedFormat`.
  - `archive_entries` a `archive_walk` nejprve validují všechny položky
    a limity (`max_items`, `max_total_bytes`, `max_archive_size`, 0 =
    bez limitu), teprve potom je řadí podle bajtů cesty a předávají
    visitoru; `WalkControl::Stop` průchod zastaví. Položky `../`, absolutní
    cesty, NUL v názvu, nepodporované typy a symlinky mířící mimo kořen
    archivu jsou odmítnuty. Kořenové položky `./` se nevrací.
  - RAR je jen pro čtení/extrakci: `create_rar_archive()` a
    `CreateFormat::Rar` byly z kódu odstraněny.
  - Fixture archivy všech šesti formátů (validní, prázdný, traversal,
    absolutní cesta, escapující symlink) jsou v `tests/fixtures/archives/`
    a generuje je deterministicky `generate.py` (Python 3 + `7z`).
- **Důsledky:** Testy 7z/RAR vyžadují nainstalovaný `7z`/`unrar`; pokud
  nástroj v prostředí chybí, integrační test vypíše srozumitelné hlášení
  a daný formát přeskočí. Offline jednotkové testy používají falešné skripty
  a chybějící cestu, takže chybějící program je ověřen i bez nástrojů.
  Externí nástroje nejsou potřeba pro detekci formátu ani pro nativní
  ZIP/TAR/TAR.GZ/TAR.XZ.
- **Ověření:** `cargo test -p rcommander-archive` (6 unit + 8 integračních
  testů) pokrývá detekci podle magic bytes, deterministický průchod všech
  šesti formátů, prázdné archivy, `WalkControl::Stop`, `../../escape`,
  absolutní cesty, escapující symlinky, všechny tři limity, chybějící
  programy a validitu dostupnostních argumentů.

## ADR-038 — Bezpečná extrakce archivů

- **Datum:** 2026-12-20
- **Stav:** přijato
- **Kontext:** E5-T02 vyžaduje extrakci vybraných položek ZIP, TAR, TAR.GZ,
  TAR.XZ, 7z a RAR s ochranou proti traversal, symlinkům, přepisu existujících
  dat a expanzním bombám. Původní prototyp v `extract.rs` a `zip.rs` zapisoval
  přímo do cíle, neznal limity, symlinky ani dočasný soubor a `zip.rs` měl
  vlastní nesynchronizovanou bezpečnostní logiku.
- **Rozhodnutí:**
  - Všechna extrakce jde přes jeden pipeline v `extract.rs`; `zip.rs`
    (`extract_zip_archive`, `extract_zip_entry`) do něj deleguje. Nejprve se
    načtou a zvalidují všechny položky archivu včetně limitů
    (`archive_entries`), teprve potom se filtrují vybrané položky, skryté
    položky (`include_hidden`) a symlinky (`preserve_symlinks`). Prázdný
    výběr je no-op, chybějící vybraná položka je `EntryNotFound` ještě před
    vytvořením cíle.
  - Limity `max_items`, `max_total_bytes` a `max_archive_size` se ověřují
    před zápisem (počet a velikost archivu) a průběžně při streamování dat
    (skutečně zapsané bajty); překročení je `LimitError` a žádná data nad
    limit se nezapíšou. Režim jen pro čtení (`read_only`, 198) odmítne
    extrakci před jakýmkoli přístupem k cíli.
  - Cílové soubory se zapisují do unikátního dočasného souboru ve stejné
    složce (`.rcommander-tmp-<pid>-<counter>`, `O_EXCL`, mode 0600). Po
    úspěchu se nastaví oprávnění a soubor se buď atomicky přejmenuje
    (`overwrite`), nebo se bez přepisu naváže pevným odkazem a dočasný název
    se odstraní. Při chybě `Drop` dočasný soubor uklidí; existující cíl
    zůstane nedotčený. Existující soubor bez `overwrite` vrací
    `AlreadyExists` (sbírá se do `ExtractionReport::errors` s přesnou cestou).
  - Všechny rodičovské složky uvnitř cíle se kontrolují přes
    `symlink_metadata`; existující symlink nebo nedirektářový komponent je
    `UnsafeTargetPath`. Přepis cílového symlinku jej nahradí (rename), cílový
    soubor nefollowuje. Symlinky z archivu se vytvoří jen po ověření, že cíl
    neopouští kořen archivu, a jen když `preserve_symlinks` je zapnuté.
  - 7z a RAR se extrahují po jednom souboru přes `7z x -so -y -spd --`
    respektive `unrar p -inul -p- --` (program + argumenty bez shellu, stdin
    zavřený, stdout streamovaný do dočasného souboru, stderr sbíraný ve
    vlákně). Chybějící program je `ExternalProgramNotFound`, selhání
    `ExtractionFailed`; neúspěch po částečném výstupu nezanechá částečný
    soubor.
  - Pro ošetření chyb cíle se používají typované varianty `AlreadyExists`,
    `UnsafeTargetPath`, `ReadOnly` a `Io` s přesnou cestou; strukturální
    chyby archivu a limity jsou fatální a vracejí se jako `Err`.
- **Důsledky:** `ExtractionOptions` je jediné místo pro limity, overwrite,
  skryté položky, symlinky a read-only; `ExtractionReport` nese počty a
  per-entry chyby cíle. Testy vytvářejí dočasné archivy jen v `tempfile`,
  nikdy nemění uživatelská data.
- **Ověření:** `cargo test -p rcommander-archive` (9 unit + 8 integračních
  čtení + 14 integračních extrakce) pokrývá všech šest formátů, prázdné
  archivy, výběr položek, traversal, absolutní cesty, escapující symlinky,
  limity před zápisem, existující cíl, atomickou náhradu, zachování dat při
  chybě, symlinky v cíli, skryté položky, hluboké cesty, prázdné adresáře,
  read-only režim, read-only cílový adresář a chybějící/selhávající externí
  nástroj.

## ADR-039 — Tvorba archivů: nativní TAR/TAR.GZ/ZIP a externí 7z

- **Datum:** 2026-12-20
- **Stav:** přijato
- **Kontext:** E5-T03 vyžaduje vytváření nových archivů (099 ZIP, 100 TAR.GZ,
  101 7z) s volbou komprese, bez přepisu existujícího archivu bez potvrzení
  a s podporou hesla, pokud jej formát/backend umí (106). Původní `create.rs`
  byl jen jednoduchý TAR prototyp bez dočasného souboru, bez atomické
  instalace, bez symlinků a bez 7z. RAR se podle 096 jen čte a extrahuje,
  nesmí se vytvářet.
- **Rozhodnutí:**
  - TAR, TAR.GZ a ZIP se vytvářejí nativně (`tar` + `flate2::write::GzEncoder`
    pro TAR.GZ, `zip::ZipWriter` pro ZIP). Volba komprese 0–9 se mapuje na
    gzip level / ZIP Stored (0) nebo Deflated (1–9) / 7z `-mx=N`. ZIP heslo
    používá AES-256 (`zip` crate s výchozí featurou `aes-crypto`), TAR a
    TAR.GZ heslo odmítnou jako `CreationError`.
  - 7z se vytváří pouze přes ověřený externí program `7z a -t7z -mx=N -y
    -snl -spd ... -- <temp_archive> <entries>` spouštěný jako program +
    argumenty bez shellu a se zavřeným stdin. `-snl` vždy zajistí, že se
    symlinky nefollowují; přeskočené symlinky (`preserve_symlinks = false`)
    se předávají jako přesné výjimky `-x!<cesta>` (spolu s `-spd` bez
    wildcard interpretace). Při hesle se předává `-p<heslo>` a `-mhe=on`
    (šifrují se i hlavičky). Chybějící program je `ExternalProgramNotFound`,
    selhání `CreationFailed`; `Debug` pro `CreationOptions` heslo redaguje.
  - Zdrojový adresář se deterministicky projde (seřazeno podle bajtů cesty),
    speciální soubory se odmítnou `UnsupportedEntry`, symlinky se při
    `preserve_symlinks` validují stejnou funkcí jako při čtení
    (`validate_symlink_target`), takže nebezpečný cíl selže ještě před
    vytvořením archivu.
  - Archiv se vždy zapisuje do dočasné cesty v cílové složce (společný
    `temp.rs`: unikátní `.rcommander-tmp-<pid>-<counter>`, soubor `O_EXCL`
    mode 0600, adresář mode 0700, `Drop` úklid). Po úspěšném dokončení a
    `sync_all` se bez `overwrite` nainstaluje pevným odkazem bez přepisu
    (`AlreadyExists` při kolizi), s `overwrite` atomickým `rename`. Při
    jakékoli chybě zůstane existující cílový archiv nedotčený a dočasná data
    se uklidí. Existující cílový adresář nebo zdroj, který není adresářem,
    jsou `CreationError`.
  - `CreateFormat` obsahuje jen `Tar`, `TarGz`, `Zip` a `SevenZ`; žádná
    varianta ani funkce pro tvorbu RARu neexistuje.
- **Důsledky:** Tvorba 7z vyžaduje nainstalovaný `7z`; offline unit testy
  ověřují chybějící i selhávající program přes falešné skripty a čištění
  dočasných dat. Testy vytvářejí archivy jen v `tempfile`, nikdy nemění
  uživatelská data.
- **Ověření:** `cargo test -p rcommander-archive` (12 unit + 8 create + 14
  extract + 8 read integračních testů) pokrývá kulatý výlet vytvoření →
  čtení → extrakce pro TAR/TAR.GZ/ZIP/7z, zachování i přeskočení symlinků
  (bez jejich následování), odmítnutí nebezpečného symlinku, existující cíl
  bez přepisu i s přepisem, chybu zápisu se zachováním původního archivu a
  úklidem, prázdné adresáře a prázdný zdroj, neplatné volby/formáty, absenci
  RAR tvorby, šifrovaný ZIP/7z a chybějící/selhávající `7z`.

## ADR-040 — Přidání do archivu bezpečným přebalením

- **Datum:** 2026-12-20
- **Stav:** přijato
- **Kontext:** E5-T04 (funkce 103) vyžaduje přidání položek do
  podporovaných zapisovatelných archivů bez přímé úpravy existujícího
  archivu. Bylo potřeba definovat podporované formáty, kolizní chování,
  zachování původních položek a atomickou náhradu se zachováním dat při
  chybě.
- **Rozhodnutí:**
  - Nové API `add_to_archive(archive_path, sources, &AddOptions)` je
    v `create.rs` a exportuje se z `lib.rs`. `AddOptions` nese
    `compression_level` (0–9), `preserve_symlinks`, `replace_existing`,
    `read_only` a `limits` (`ArchiveLimits`). `AddReport` vrací počty
    `added`, `skipped` a `replaced`.
  - Zapisovatelné jsou pouze formáty, které umí i tvorba: TAR, TAR.GZ, ZIP
    a 7z. TAR.XZ a RAR jsou pro přidání odmítnuty `UnsupportedFormat`
    (read-only formáty), neznámý obsah selže už v `detect_format`.
  - Existující archiv se nikdy neupravuje přímo. V cílové složce se vytvoří
    dočasný adresář (`.rcommander-tmp-...`, mode 0700, `Drop` úklid), do
    `staging` se bezpečně extrahuje celý původní archiv se zapnutými limity,
    `preserve_symlinks` a `include_hidden`, takže se zachovají všechny
    původní položky včetně skrytých souborů, prázdných adresářů a bezpečných
    symlinků.
  - Nové zdroje (soubory, adresáře nebo symlinky) se pojmenují podle svého
    `file_name` a deterministicky se projdou bez následování symlinků;
    speciální soubory jsou `UnsupportedEntry`, nebezpečné symlinky se při
    `preserve_symlinks` odmítnou stejnou validací jako při čtení. Zdrojové
    symlinky se při `preserve_symlinks = false` přeskočí a započítají do
    `skipped`; původní symlinky v archivu se vždy zachovají.
  - Kolize přesné cesty s existující položkou (soubor vs. soubor/adresář,
    adresář vs. soubor/symlink) vrací `EntryCollision` a archiv nemění.
    S `replace_existing = true` se existující položka bezpečně nahradí
    (adresář se odstraní rekurzivně, soubor/symlink `remove_file`).
    Sloučení nového adresáře s existujícím adresářem je povoleno bez
    `replace_existing`; jeho obsah se přidá po jednotlivých položkách.
    Duplicitní cesty mezi novými zdroji jsou také `EntryCollision`.
  - Z staging se vytvoří nový archiv do dočasné cesty uvnitř téhož
    dočasného adresáře. Před náhradou se ověří `detect_format` (musí
    odpovídat původnímu formátu) a `archive_entries` (všechny položky
    projdou validací a limity), obnoví se oprávnění původního archivu,
    soubor se `sync_all` a teprve potom se atomicky nahradí původní archiv
    pomocí `rename` ve stejné složce. Při jakékoli chybě se dočasný adresář
    uklidí a původní archiv zůstane byte-for-byte nedotčený.
  - Přidání funguje i pro prázdný seznam zdrojů jako bezpečný no-op;
    `read_only` a neplatná úroveň komprese se odmítnou před přístupem
    k archivu. Hesla pro šifrované archivy přidá E5-T05.
- **Důsledky:** Přidání vyžaduje dočasný prostor v cílové složce a pro
  velké archivy je pomalejší než přímá úprava, ale zachovává původní data
  při chybě a neumožňuje traversal ani nebezpečné symlinky. 7z přidání
  vyžaduje nainstalovaný `7z`.
- **Ověření:** `cargo test -p rcommander-archive` (12 unit + 5 add + 8
  create + 14 extract + 8 read integračních testů) pokrývá přidání
  souboru/adresáře pro TAR/TAR.GZ/ZIP/7z, zachování původních položek
  včetně skrytých/prázdných/symlinků, symlink volby a odmítnutí
  escapujícího symlinku, kolizi s `replace_existing` i bez něj, sloučení
  adresářů, chybu při přebalení (nečitelný zdroj) s nezměněným archivem a
  úklidem, read-only/neplatnou kompresi, TAR.XZ/RAR/neznámý obsah,
  chybějící archiv a archiv-adresář.

## ADR-041 — Test integrity archivů a heslem chráněné archivy

- **Datum:** 2026-12-21
- **Stav:** přijato
- **Kontext:** E5-T05 (funkce 105, 106) vyžaduje ověření integrity všech
  podporovaných formátů s jasným výsledkem a bez předstíraného úspěchu při
  chybě externího programu. Zároveň je potřeba bezpečně otevírat šifrované
  archivy (ZIP, 7z, RAR podle možností backendu) a předávat heslo tak, aby
  se nikdy neobjevilo v logu, chybové zprávě, `Debug` výstupu ani TOML.
- **Rozhodnutí:**
  - Nový modul `crates/archive/src/integrity.rs` exportuje
    `test_archive_integrity(archive_path, &IntegrityOptions)` a
    `IntegrityReport { format, entries, total_bytes }`. `IntegrityOptions`
    nese volitelné `password` (redigované v `Debug`) a `ArchiveLimits`.
  - Před vlastním čtením dat se archiv načte a validuje přes
    `archive_entries_with_password` (formát, traversal, absolutní cesty,
    nepodporované typy, symlinky, limity). Selhání čtení při listování se
    mapuje na `ArchiveError::IntegrityFailed`; chybějící soubor zůstává
    `Io`, limity `LimitError`, traversal `PathTraversal`, neznámý obsah
    `UnsupportedFormat`, chybějící nástroj `ExternalProgramNotFound`.
  - Nativní TAR/TAR.GZ/TAR.XZ se čtou celé do `io::sink()` a po konci TAR
    se dočte zbytek streamu, aby se ověřily gzip CRC/délka, xz checksum
    a zachytilo zkrácení. ZIP se čte po jednotlivých položkách do konce
    (CRC a AES autentizační tag se ověřují při dočtení). Chyby čtení dat
    jsou `IntegrityFailed`.
  - 7z se ověřuje přes `7z t -y -p<heslo> -- <archiv>`, RAR přes
    `unrar t -p<heslo> -- <archiv>` (program + argumenty, stdin zavřené,
    bez shellu). Nenulový exit je vždy `IntegrityFailed` (nikdy úspěch).
    Prázdné archivy 7z/RAR se po úspěšném ověření listování externím
    testem neověřují, protože `unrar t` vrací pro platný prázdný RAR kód 10
    („No files to extract“).
  - Heslo se předává jako jediný argument `-p<heslo>` (nebo `-p-` bez
    hesla, což zakáže interaktivní prompt). Nikdy se nepoužívá shell ani
    proměnná prostředí. Výstup externích programů se před vložením do chyby
    rediguje (`redact_password` nahradí výskyt hesla `<redacted>`).
    `ExtractionOptions`, `CreationOptions`, `AddOptions` i `IntegrityOptions`
    mají ruční `Debug`, který heslo zobrazí jen jako `<redacted>`.
  - Nové chybové varianty `ArchiveError::PasswordRequired`,
    `InvalidPassword` a `IntegrityFailed` nesou jen cestu k archivu
    (případně popis bez hesla). Chyby šifrování se rozlišují: bez hesla
    `PasswordRequired`, se špatným heslem `InvalidPassword`; u
    nešifrovaného archivu se heslo ignoruje. ZIP používá
    `by_index_decrypt` a mapuje `PASSWORD_REQUIRED`/`InvalidPassword`;
    externí nástroje se detekují podle výstupu obsahujícího „password“ nebo
    „encrypted“.
  - `archive_entries_with_password` a `archive_walk_with_password` jsou
    nové varianty stávajícího API; `archive_entries`/`archive_walk` zůstaly
    bez hesla. `ExtractionOptions` a `AddOptions` dostaly `password`;
    `add_to_archive` šifrovaný archiv extrahuje i přebalí se stejným heslem
    a před náhradou ověří nový archiv s heslem. TAR/TAR.GZ heslo odmítnou
    jako nepodporované.
  - Spouštění externích nástrojů (`spawn_with_retry`) krátce opakuje spawn
    při `ExecutableFileBusy` (ETXTBSY), což odstraňuje přechodnou chybu při
    souběžném vytváření a spouštění testovacích skriptů v multithreadovém
    testovacím procesu; shell se stále nepoužívá.
- **Důsledky:** Integrita 7z/RAR vyžaduje nainstalovaný `7z`/`unrar` a
  jejich selhání je vždy hlášeno jako chyba. Šifrovaný RAR nelze v testech
  vytvořit bez zakázaného `rar` (tvorba RARu je podle 096 zakázaná), takže
  RAR je testován na nešifrovaných fixture a předávání hesla pro RAR je
  pokryté unit testy s falešným skriptem. Heslo je viditelné v seznamu
  procesů operačního systému po dobu běhu `7z`/`unrar` (dané jejich CLI);
  v aplikaci, logu ani TOML se neukládá.
- **Ověření:** `cargo test -p rcommander-archive` (17 unit + 5 add + 8
  create + 14 extract + 4 integrity/password + 8 read integračních testů)
  pokrývá platné i prázdné archivy všech šesti formátů, zkrácené archivy,
  poškození dat se zachovanými hlavičkami (ZIP CRC, RAR CRC), neznámý
  obsah, limity a traversal, šifrované ZIP/7z bez hesla, se špatným a se
  správným heslem (listování, extrakce, integrita, přebalení), redakci
  hesla v chybách a `Debug`, chybějící nástroj a selhání externího
  programu, které nikdy nevrací úspěch. Testy 7z/RAR se při chybějícím
  nástroji přeskočí s výpisem; offline unit testy chybějící program ověřují
  vždy.

## ADR-042 — TUI integrace archivů a režim pouze pro čtení v etapě 5

- **Datum:** 2026-12-21
- **Stav:** přijato
- **Kontext:** E5-T06 vyžaduje procházení archivu Enterem, extrakci vybraných
  položek, tvorbu, přidání a test integrity z TUI bez blokování smyčky událostí
  a s blokací zápisů v režimu pouze pro čtení. `SPEC.md` řadí plné vynucení
  read-only (198) až do etapy 7, ale archivní zápisy musí být blokované už
  v etapě 5.
- **Rozhodnutí:**
  - `rcommander-tui` nově závisí na `rcommander-archive`; `ArchivePanel` je
    čistý read-only model nad už validovanými položkami a `archive_worker`
    spouští `ArchiveRequest` (extrakce, tvorba, přidání, test integrity)
    v pracovním vlákně s výsledkem přes `mpsc` kanál. Event loop výsledky
    odebírá neblokujícím `try_recv` stejně jako u hledání.
  - Do keymapy přibyly akce `ExtractArchive` (`Ctrl+Shift+E`),
    `CreateArchive` (`Ctrl+Shift+A`), `AddToArchive` (`Alt+Shift+A`) a
    `TestArchive` (`Alt+Shift+T`); jsou výchozí v obou profilech a tedy
    dostupné i z příkazové palety. Konflikty řeší stávající validace keymapy.
  - `ArchivePanel` drží vlastní prefix, kurzor, značky a výběr; původní
    `Panel` se nemění, takže `Esc` vrací do původního panelu se zachovanými
    značkami, kurzorem i rychlým filtrem. Soubory uvnitř archivu se
    neotevírají interním prohlížečem, jen nabídnou extrakci.
  - `general.read_only` je nové booleovské pole konfigurace (výchozí `false`)
    a `ShellOptions::read_only`; v etapě 5 blokuje extrakci, tvorbu a přidání
    do archivů srozumitelným oznámením ještě před spuštěním workeru. Čtení a
    test integrity zůstávají povolené. Ostatní zápisy aplikace a jejich
    globální vynucení zůstávají úkolem etapy 7 (198), aby etapa 5
    nepředstírala hotovou funkci 198.
- **Důsledky:** Archivní operace z TUI sdílejí bezpečnostní pipeline
  `rcommander-archive` (validace, limity, atomické dokončení, redakce hesel).
  V TUI zatím není dialog pro zadání hesla ani volbu formátu při tvorbě:
  tvorba používá ZIP, šifrované archivy při čtení/extraktu vrátí
  `PasswordRequired`/`InvalidPassword` s cestou. Toto omezení je popsáno v
  dokumentaci a nevydává se za hotovou funkci 106 v UI.
- **Ověření:** `crates/tui/src/archive_panel.rs` a `archive_worker.rs` mají
  unit testy; `crates/tui/src/ui.rs` TestBackend testy pokrývají vstup do
  archivu, navigaci, extrakci z palety přes kanál, chybový stav s přesnou
  cestou, klávesové mapování a malý terminál; `crates/tui/tests/acceptance.rs`
  ověřuje tvorbu, přidání, integritu a read-only blokaci.

## ADR-043 — FTP/FTPS backend a společné základy vzdálených backendů

- **Datum:** 2026-12-21
- **Stav:** přijato
- **Kontext:** E6-T01 požaduje read/write adaptéry FTP (108) a FTPS (109)
  s poctivými schopnostmi, ověřením TLS certifikátu a bezpečným zacházením
  s přihlašovacími údaji. Vzdálené backendy potřebují společné rozšíření
  `FileBackend` pro čtení a bezpečný zápis celého souboru a typované chyby
  pro spojení, autentizaci a ověření.
- **Rozhodnutí:**
  - Pro FTP/FTPS se používá `suppaftp` 6.3 s features `rustls` a `no-log`.
    `no-log` je záměrné: potlačí logování knihovny, aby se příkaz `PASS`
    a uživatelské jméno nikdy neobjevily v logu; aplikace loguje přes
    `tracing` jen vlastní redigované zprávy.
  - FTPS je explicitní (`AUTH TLS` před přihlášením, chráněný datový kanál).
    Implicitní FTPS není podporován a je dokumentován jako omezení.
    Certifikáty se vždy ověřují přes rustls 0.23 (systémové a Mozilla kořeny,
    volitelně doplněné PEM souborem `ca_cert_file`); ověření nelze vypnout.
    Neznámý certifikát nebo nesouhlasící název selže jako
    `CoreError::Verification` ještě před odesláním `USER`/`PASS`.
  - `FtpCredentials` a `FtpConfig` mají ruční `Debug` s `<redacted>` pro
    uživatelské jméno i heslo a neimplementují `Serialize`, takže se nemohou
    dostat do TOML. CR/LF/NUL v hodnotách jsou odmítnuty. Chybové zprávy
    obsahují jen server, operaci a důvod bez přihlašovacích údajů.
  - Vzdálené cesty musí být absolutní UTF-8 bez `.`/`..` složek a řídicích
    znaků; názvy položek procházejí validací (žádný `/`, `.`, `..`, řídicí
    znaky, NUL ani non-UTF-8). Kontrola proběhne před odesláním příkazu.
  - `FileBackend` dostalo `read_file` a `write_file(parent, name, content,
    replace)`; `LocalBackend` je implementuje přes dočasný soubor ve stejné
    složce a bezpečnou instalaci bez přepisu/`rename`, s úklidem při chybě.
    FTP implementuje streamovací varianty `download_to`/`upload_from` nad
    stejným bezpečným modelem. `Capabilities` FTP uvádí `streaming = true`
    a `atomic_rename`, `chmod`, `chown`, `symlink`, `hardlink`, `resume =
    false`; nepodporované operace vrací `Unsupported`, nikdy se netváří jako
    lokální souborový systém.
  - Zápis na FTP jde vždy nejprve do dočasného souboru v cílové složce,
    ověří se velikost přes `SIZE` (pokud ji server podporuje), a teprve pak
    se instaluje přes `RNFR`/`RNTO`. Při nahrazování existujícího cíle se
    původní cíl nejprve přesune na záložní jméno a při selhání se obnoví;
    dočasná data se uklidí. Kopie adresáře používají dočasný cílový strom
    a rekurzivní mazání; `rename` není deklarován jako atomický.
  - Chyby serveru se mapují na typované `CoreError`: 530 na `Authentication`,
    rozpoznatelné texty 550 na `NotFound`/`PermissionDenied`/`AlreadyExists`
    (`Io` s přesnou cestou), ostatní stavy na `Remote { operation, path,
    reason }`, síťové/TLS chyby na `Connection`/`Verification`.
  - Offline testy používají vestavěný loopback FTP/FTPS server v
    `crates/fs-remote/src/ftp/test_server.rs` (in-memory souborový systém,
    volitelné vypnutí MLSD, simulovaná chyba `STOR`, self-signed certifikát
    z `rcgen` jen pro testy). Volitelné integrační testy proti izolovanému
    lokálnímu serveru jsou v `crates/fs-remote/tests/ftp_integration.rs` a
    jsou ve výchozím stavu `#[ignore]`.
- **Důsledky:** FTP/FTPS backend je použitelný bez TUI a bez sítě v testech;
  `suppaftp` je jediná nová síťová závislost pro E6-T01 vedle rustls
  a kořenových certifikátů. `read_file`/`write_file` rozšiřují kontrakt
  `FileBackend` i pro lokální backend, takže další vzdálené backendy a přenos
  mezi servery (E6-T05) mohou sdílet stejný model. Implicitní FTPS a FTP
  příkazy nad rámec základního přenosu nejsou součástí tohoto úkolu.
- **Ověření:** `cargo test -p rcommander-fs-remote --lib` pokrývá validaci
  cest a názvů, redakci `Debug`, chyby konfigurace/autentizace/spojení,
  MLSD i fallback `LIST`, čtení a zápis přes dočasné soubory včetně úklidu
  při selhání, adresáře, přejmenování, přesun, kopii, mazání, nepodporované
  operace, ověření FTPS certifikátu, odmítnutí neznámého certifikátu a
  špatného jména před odesláním přihlašovacích údajů a FTPS operace.
  `cargo test --workspace` prošel (795 testů, 0 selhalo).

## ADR-044 — SFTP backend, ověření SSH host key a klíče/agent

- **Datum:** 2026-12-22
- **Stav:** přijato
- **Kontext:** E6-T02 požaduje SFTP (110), SSH klíče (112) a SSH agenta
  (121, 122) s ověřením host key, bez ukládání tajných údajů do TOML/logu
  a s poctivými schopnostmi. SFTP nemá jednotný atomický rename, chmod,
  symlinky ani resume a backend nesmí předstírat, že je lokální souborový
  systém.
- **Rozhodnutí:**
  - Používá se `russh` 0.63 (`default-features = false`, feature `ring`) pro
    SSH transport a `russh-sftp` 4.0 pro protokol. Každý backend vlastní
    vlastní current-thread Tokio runtime, na kterém běží spojení a SFTP
    session; synchronní `FileBackend` API volá `Runtime::block_on`.
  - Host key se ověřuje v `Handler::check_server_key` proti `known_hosts`
    (`$HOME/.ssh/known_hosts` nebo explicitní `with_known_hosts_file`).
    Neznámý klíč vrací `CoreError::Verification` s SHA-256 fingerprintem,
    změněný klíč je odmítnut vždy (i s trust-on-first-use) a host certifikáty
    jsou odmítnuty. `with_trust_new_host_keys(true)` klíč uloží a zaloguje
    fingerprint jako varování — nikdy tiše.
  - Autentizace je klíčovým souborem (`SftpAuth::KeyFile`, RSA s
    `HashAlg::Sha256`) nebo přes ssh-agent (`SftpAuth::Agent`,
    `SSH_AUTH_SOCK`, `request_identities`). Žádné heslo ani passphrase se
    neukládají; `SftpConfig` nemá `Serialize` a jeho `Debug` rediguje
    uživatelské jméno. Chybějící klíč/agent je typovaná
    `Config`/`Authentication` chyba.
  - `FileBackend` je implementováno pro `list`, `stat`, `create_dir`,
    `create_file` (`CREATE|EXCLUDE|WRITE`), `read_file`, `write_file` přes
    dočasný soubor, `rename`, streamovací rekurzivní `copy`, `move_entry`
    (v rámci složky rename, mezi složkami kopie → ověření → smazání zdroje)
    a rekurzivní `remove_entry` bez následování symlinků.
    `create_symlink`/`create_hardlink`/`chmod`/`chown` vrací `Unsupported`.
  - `Capabilities` uvádí `atomic_rename`, `chmod`, `chown`, `symlink`,
    `hardlink`, `resume` = `false`, `streaming` = `true`. SFTP chyby se
    mapují na `Io` (`NoSuchFile`/`PermissionDenied`), `Connection`
    (`Timeout`/`IO`/`NoConnection`), `Verification` (host key) a `Remote`
    s očištěným a délkově omezeným textem serveru.
  - Společné `validate_host` a `validate_credential_value` byly přesunuty
    z `ftp.rs` do `common.rs`, aby je FTP i SFTP sdílely bez závislosti
    jednoho backendu na druhém.
- **Důsledky:** SFTP backend je testovatelný offline (validace, host key
  politika, mapování atributů a chyb) a síťové testy jsou oddělené
  v `tests/sftp_integration.rs` (`#[ignore]`, konfigurace přes
  `RCOMMANDER_SFTP_*`). Nová závislost `russh`/`russh-sftp`/`tokio` je
  odůvodněná přímo protokolem SFTP; `smbclient` ani jiné externí nástroje
  nejsou potřeba.
- **Ověření:** `cargo test -p rcommander-fs-remote --lib` (26 SFTP unit
  testů) pokrývá validaci konfigurace, redakci `Debug`, přijetí známého
  klíče, odmítnutí neznámého/změněného klíče, trust-on-first-use zápis,
  port `[host]:port`, mapování atributů a chyb a čištění textu serveru.
  `cargo test --workspace` prošel (821 testů, 0 selhalo; 3 síťové
  integrační `#[ignore]`). SFTP integrační test proti izolovanému `sshd`
  nebyl spuštěn, protože `sshd` v prostředí chybí.

## ADR-045 — SMB/Samba backend

- **Datum:** 2026-12-22
- **Stav:** přijato
- **Kontext:** E6-T03 požaduje SMB/Samba backend (funkce 113) s poctivými
  schopnostmi, bezpečným ověřováním přihlášení, bez tajných údajů v TOML
  a logu a s offline testy; volitelné integrační testy smějí mluvit jen
  s izolovaným lokálním Samba serverem. SMB nezaručuje atomický rename,
  chmod, chown, symlinky ani resume a backend nesmí předstírat, že je
  lokální souborový systém.
- **Rozhodnutí:**
  - Používá se `smb2` 0.44.0 (čistě Rust, licence MIT OR Apache-2.0,
    výchozí feature `tokio`) pro SMB 2/3 včetně NTLM přihlášení, podepisování
    a volitelného šifrování. Verze 0.34.1 byla zamítnuta, protože pinuje
    `ctutils >=0.4.2, <0.4.3`, což koliduje se zamčeným stromem `russh`
    (`crypto-bigint` vyžaduje `ctutils >=0.4.5`); 0.44.0 tuto vazbu uvolňuje.
  - Backend vlastní vlastní current-thread Tokio runtime; synchronní
    `FileBackend` API volá `Runtime::block_on`. `ClientConfig` používá
    `auto_reconnect = false`, `dfs_enabled = false` (žádné skryté připojení
    a předávání přihlašovacích údajů na jiný server podle DFS referalu),
    `compression = true` a nakonfigurovaný timeout. `require_encryption`
    zůstává `false`: pojmenované účty v `smb2` vždy podepisují všechny
    požadavky a odpovědi a nepodepsaná odpověď je odmítnuta jako
    `SignatureInvalid`; šifrování se aktivuje, když ho server nebo share
    vyžaduje. Vynucení šifrování by znemožnilo připojení k serverům bez
    SMB3 šifrování, proto není výchozí.
  - Prázdné uživatelské jméno je odmítnuto a host ani anonymní session se
    nepoužívají; `smb2` navíc odmítne, když server na pojmenovaný účet
    odpoví host nebo anonymní session (`GuestSessionRefused`). Chyby
    přihlášení jsou typované `Authentication`, ověření podpisu/negotiate
    `Verification`.
  - `SmbCredentials` a `SmbConfig` mají ruční `Debug` s `<redacted>` pro
    uživatelské jméno, heslo i doménu a neimplementují `Serialize`, takže se
    nemohou dostat do TOML. CR/LF/NUL v přihlašovacích údajích, prázdný nebo
    řídicí znaky obsahující host, neplatný název share (prázdný, `.`, `..`,
    `/`, `\`, řídicí znaky), port 0 a nulový timeout jsou odmítnuty před
    jakýmkoli síťovým spojením. Chybové zprávy obsahují jen server, operaci
    a bezpečný důvod, nikdy přihlašovací údaje.
  - Vzdálené cesty jsou absolutní UTF-8 bez `.`/`..` složek a řídicích
    znaků; názvy položek procházejí společnou validací (žádný `/`, `.`, `..`,
    řídicí znaky, NUL ani non-UTF-8). SMB cesta je relativní vůči share:
    `/` se mapuje na `""` a `/a/b` na `"a/b"`; `\` zůstává běžným znakem
    názvu. Výpis ze serveru zahazuje `.` a `..` a každý název znovu
    validuje.
  - `Capabilities` uvádějí `atomic_rename`, `chmod`, `chown`, `symlink`,
    `hardlink`, `resume` = `false` a `streaming` = `true`;
    `create_symlink`, `create_hardlink`, `chmod` a `chown` vrací
    `Unsupported`. Metadata neinventují POSIX práva ani uid/gid (zůstávají
    0); příznak read-only se na mode nepřekládá. Odkazy se mapují na
    `FileKind::Symlink` a `target_is_directory` podle serveru.
  - `FileBackend` je implementováno pro `list`, `stat`, `create_dir`,
    `create_file` (create-new přes `create_file_writer_exclusive`),
    `read_file` (pipelined čtení), `write_file`, `rename`, streamovací
    rekurzivní `copy`, `move_entry` a rekurzivní `remove_entry`.
    `write_file` zapisuje do unikátního dočasného souboru
    `.rcommander_tmp_<pid>_<counter>` ve stejné složce, pak ho nainstaluje
    přes `rename_with` s `replace_if_exists` podle potvrzení a při chybě
    dočasný soubor uklidí, takže původní cíl zůstane nedotčený. Kopie
    adresáře používají dočasný strom `.rcommander_copy_...`, po zkopírování
    ověří názvy, typy a velikosti a teprve pak strom nainstalují; při chybě
    ho uklidí. Přesun v rámci složky používá rename, mezi složkami nejprve
    zkopíruje a ověří cíl a teprve potom smaže zdroj (selhání mazání zdroj
    zachová a obě strany zůstanou konzistentní). Rekurzivní mazání jde
    zdola nahoru a odkazy maže přes `delete_link` bez následování cíle;
    kopie a přesun odkazu mezi složkami jsou odmítnuty jako `Unsupported`.
  - Chyby `smb2` se mapují na typované `CoreError`: `AuthRequired`,
    `SigningRequired` a `GuestSessionRefused` na `Authentication`;
    `SignatureInvalid` a `NegotiateValidationFailed` na `Verification`;
    `AccessDenied`, `NotFound` a `AlreadyExists` na `Io` s odpovídajícím
    druhem; `InvalidName` na `Refused`; `Unsupported` na `Unsupported`;
    `ConnectionLost`, `TimedOut` a `SessionExpired` na `Connection`;
    ostatní na `Remote` s očištěným a na 200 znaků omezeným textem.
    Neexistující share při připojení je `Config`.
  - Offline testy používají interní seam `SmbOps` (skutečná implementace nad
    `smb2` a in-memory fake souborový systém pro testy), protože `smb2`
    neumožňuje veřejně spustit `SmbClient` nad mock transportem. Volitelný
    integrační test proti izolovanému lokálnímu Samba serveru je
    v `crates/fs-remote/tests/smb_integration.rs`, je `#[ignore]` a čte
    konfiguraci z `RCOMMANDER_SMB_TEST_*`; žádný reálný server ani fixture
    soubory se necommitují.
- **Důsledky:** SMB backend je čistě Rust bez externího `smbclient`,
  testovatelný offline a bez ukládání tajných údajů. Host/anonymní přístup
  není podporován (vědomé bezpečnostní omezení); šifrování není vynucené,
  pouze podepisování pojmenovaných účtů. SMB odkazy nelze přenášet mezi
  složkami a `rename` není deklarován jako atomický.
- **Ověření:** `cargo test -p rcommander-fs-remote --lib` (37 SMB unit
  testů, celkem 80 unit testů `fs-remote`) pokrývá validaci konfigurace,
  redakci `Debug`, mapování chyb a metadat, `list`/`stat`/`read_file`,
  `create_dir`/`create_file`, bezpečný zápis včetně úklidu při selhání a
  zachování cíle, `rename`, kopie souborů i adresářů včetně odmítnutí
  odkazů a úklidu, přesun v rámci i mezi složkami, mazání stromu bez
  následování odkazů a nepodporované operace. `cargo test --workspace`
  prošel (858 testů, 0 selhalo; 4 síťové integrační `#[ignore]`). SMB
  integrační test proti izolovanému Samba serveru nebyl spuštěn, protože
  v prostředí chybí `smbd`/`smbclient`/`smbpasswd`.

## ADR-046 — Uložené profily připojení a systémová klíčenka

- **Datum:** 2026-12-22
- **Stav:** přijato
- **Kontext:** E6-T04 požaduje ukládat a načítat profily vzdálených
  připojení (funkce 120) a hesla ukládat pouze do systémové klíčenky
  (funkce 123). TOML nesmí obsahovat hesla ani tokeny, validace musí
  odmítnout citlivé klíče a chybná pole s názvem pole, chybějící klíčenka
  musí být srozumitelná chyba bez pádu a bez plaintextového fallbacku a
  logy nesmí obsahovat tajné údaje.
- **Rozhodnutí:**
  - Schéma `[connections] profiles` v `crates/config/src/model.rs` používá
    `ConnectionProfile` s poli `name`, `kind` (`ftp`/`ftps`/`sftp`/`smb`),
    `host`, volitelný `port`, `username` a volitelnými protokolovými
    parametry (`share`/`domain` pro SMB, `tls_server_name`/`ca_cert_file`
    pro FTPS, `auth`/`key_file`/`known_hosts_file`/`trust_new_host_keys`
    pro SFTP). Výchozí porty jsou 21, 22 a 445. Názvy profilů jsou
    jedinečné, bez řídicích znaků; host, uživatel, share, doména, TLS jméno
    i cesty se validují s přesnou cestou pole. Pole patřící jinému
    protokolu jsou odmítnuta, plain FTP nepřijímá TLS pole, SFTP `auth =
    "key"` vyžaduje absolutní `key_file`, `auth = "agent"` jej odmítá.
  - Před deserializací `Config::from_toml_str` rekurzivně skenuje celou
    sekci `[connections]` (včetně profilů) přes `toml::Value`; klíč
    normalizovaný na malá písmena bez `_`/`-` obsahující `password`,
    `passphrase`, `secret` nebo `token`, případně přesně `passwd`, `apikey`,
    `accesskey`, `privatekey` nebo `credentials`, vrací
    `ConfigError::Invalid` s cestou pole (např.
    `connections.profiles[0].password`) a hodnotu nikdy neopakuje.
  - Systémová klíčenka je v `crates/fs-remote/src/keyring.rs`: `SecretStore`
    trait (`store_password`/`load_password`/`delete_password`), produkční
    `SystemKeyring` nad crate `keyring` 3.6.3 s `default-features = false`,
    `async-secret-service` a `crypto-rust` (čistě Rust D-Bus/zbus klient
    Secret Service, licence MIT OR Apache-2.0; synchronní
    `dbus-secret-service` vyžaduje `pkg-config`/`libdbus-1` hlavičky, které
    v prostředí nejsou). Služba je `rcommander`, účet je název profilu.
    Chybějící služba nebo zamčená kolekce se mapuje na typovanou
    `KeyringError::Unavailable`, chybějící položka na `NotFound`, chyby
    platformy na bezpečně shrnuté `Storage`/`Unavailable` bez surových dat.
    Neexistuje mock ani plaintextový fallback; testy injectují vlastní fake
    `SecretStore`.
  - `crates/fs-remote/src/profile.rs` poskytuje `resolve_profile` a
    `connect_profile`: profil se nejprve zvaliduje, pro FTP/FTPS/SMB se
    teprve potom načte heslo z klíčenky a sestaví `FtpConfig`/`SmbConfig`,
    SFTP klíčenku vůbec nepoužívá. `ProfileBackendConfig` i konfigurace
    backendů redigují přihlašovací údaje v `Debug` a neimplementují
    `Serialize`. Chyby jsou `CoreError::Config` s názvem profilu a bez
    hesla nebo uživatelského jména.
  - `ConfigStore::save`/`save_config` v `crates/config/src/load.rs` zapisují
    validovanou konfiguraci atomicky přes dočasný soubor s mode `0600`;
    nevalidní profil nebo citlivý klíč soubor nezmění. `config.example.toml`
    obsahuje zakomentovaný příklad všech čtyř typů profilů a prázdné
    `profiles = []`.
- **Důsledky:** Profily jsou čitelné a přenositelné v TOML bez tajemství;
  hesla jsou vázaná na název profilu v systémové klíčence, takže po
  přejmenování profilu je nutné heslo uložit znovu. Bez běžícího Secret
  Service nelze FTP/FTPS/SMB profil připojit (SFTP s klíčem/agentem funguje
  nezávisle), ale aplikace nespadne a nabídne srozumitelnou chybu. TUI
  napojení vzdálených backendů a správa profilů nejsou součástí tohoto
  úkolu.
- **Ověření:** `crates/config` testuje parsování a roundtrip všech čtyř
  typů profilů, citlivé klíče v profilu i v `[connections]` včetně
  neopakování hodnoty, chyby názvu/hostu/uživatele/portu/share/domény/
  auth/cest s názvem pole, ukládání bez tajemství s mode `0600` a
  zachování původního souboru při nevalidním profilu. `crates/fs-remote`
  testuje mapování chyb klíčenky, validaci profilů, fake `SecretStore`,
  chybějící službu/heslo, nepoužití klíčenky u SFTP agenta, redakci
  `Debug` a zachycení logů bez tajemství. Integrační test
  `tests/keyring_integration.rs` ověřuje skutečný `SystemKeyring` v
  izolovaném podprocesu s neplatnou D-Bus adresou (srozumitelná chyba bez
  pádu); skutečný roundtrip je `#[ignore]` s `RCOMMANDER_KEYRING_TEST=1`
  a nebyl spuštěn, protože prostředí nemá izolovaně spuštěnou Secret
  Service. `cargo test --workspace` prošel (0 selhalo); podrobné počty jsou
  v `PROGRESS.md`.

## ADR-047 — Přenos mezi vzdálenými servery

- **Datum:** 2026-12-22
- **Stav:** přijato
- **Kontext:** E6-T05 (funkce 124) požaduje přenášet soubory a stromy mezi
  dvěma vzdálenými backendy bezpečným způsobem: dokončenou kopii nejprve
  ověřit (velikost/obsah) a teprve potom smazat zdroj; dočasná data uklidit,
  původní cíl při chybě nepoškodit a respektovat rozdílné schopnosti
  backendů.
- **Rozhodnutí:**
  - `crates/fs-remote/src/transfer.rs` poskytuje generický
    `transfer_entry(source_backend, source, destination_backend,
    destination_parent, name, TransferOptions)` pracující výhradně nad
    `FileBackend`, takže kombinace lokálního a vzdáleného backendu nebo
    dvou vzdálených backendů sdílí stejnou bezpečnostní logiku. `FileBackend`
    zatím nemá proudové API, proto se obsah souboru přenáší přes
    `read_file`/`write_file` do dočasného souboru v cílové složce; backendy
    samy streamují uvnitř těchto metod.
  - Před zápisem proběhne preflight celého stromu: validují se názvy,
    metadata a schopnosti cíle; strom se symlinkem do backendu bez
    `capabilities().symlink` je odmítnut ještě před vytvořením dočasných dat.
    Speciální soubory jsou odmítnuty jako `Unsupported`.
  - Zápis jde do jedinečného jména `.rcommander-transfer-tmp-*` v cílové
    složce. Po dokončení se ověří typ, velikost, obsah souborů, cíle symlinků
    a struktura celého stromu. Existující cíl se při `replace = false`
    odmítne před zápisem; při `replace = true` se původní cíl přejmenuje na
    `.rcommander-transfer-bak-*`, nainstaluje se ověřená kopie, znovu se
    ověří cílová cesta a teprve pak se záloha odstraní. Při selhání se
    staging uklidí, záloha se vrátí na původní jméno a zdroj zůstane
    nedotčený (chyba restore je hlášena s cestou zálohy).
  - V režimu `TransferMode::Move` se zdroj maže až po úspěšném ověření
    nainstalované cílové cesty; selhání smazání zdroje nechá ověřenou kopii
    na místě a vrátí chybu. Přenos na sebe sama nebo adresáře do vlastního
    podstromu v témže backendu se odmítne před zápisem.
  - Chybové cesty ověřování ukazují na cílovou cestu, ne na interní
    dočasné jméno.
- **Důsledky:** Všechny backendy získají jednotný bezpečný server-to-server
  přenos bez duplicitní logiky. Cena je dvojí čtení obsahu při ověřování
  (zdroj i cíl) a dočasná paměťová kopie celého souboru, dokud `FileBackend`
  nedostane streamingové API (granularitu průběhu řeší ADR-048).
- **Ověření:** `crates/fs-remote/src/transfer.rs` při dokončení E6-T05
  obsahoval 10 offline testů s in-memory fake backendy (E6-T06 přidal 3
  testy průběhu a zrušení, celkem 13): kopie souboru bez změny zdroje, přesun stromu
  se symlinky (zdroj smazán až po ověření), kolize bez náhrady, chyba
  uprostřed stromu s úklidem stagingu a zachováním cíle i zdroje, poškozená
  kopie (velikost/obsah) bez instalace a bez smazání zdroje, potvrzená
  náhrada s úklidem zálohy, strom se symlinkem do backendu bez podpory
  symlinků odmítnutý před zápisem, selhání smazání zdroje se zachováním
  ověřené kopie a odmítnutí přenosu na sebe. `cargo test --workspace`
  tehdy prošel (889 testů, 0 selhalo, 6 ignorovaných).


## ADR-048 — Průběh přenosů a přenosy na pozadí

- **Datum:** 2026-12-22
- **Stav:** přijato
- **Kontext:** E6-T06 (funkce 128, 129) požaduje zobrazovat průběh přenosu
  s celkovým i přeneseným objemem a chybovým stavem a spouštět přenosy na
  pozadí bez blokování render smyčky TUI. Fronta přenosů jako celek patří až
  do etapy 7 (feature 125).
- **Rozhodnutí:**
  - `crates/fs-remote/src/transfer.rs` přidává
    `transfer_entry_with_progress(..., on_progress)` s typy `TransferPhase`
    (`Scanning`, `Copying`, `Verifying`, `Installing`, `RemovingSource`) a
    `TransferProgress` (`phase`, `total_files`, `completed_files`,
    `total_bytes`, `transferred_bytes`). Původní `transfer_entry` je tenký
    obal s prázdným callbackem. `FileBackend` stále nabízí jen celo-souborové
    `read_file`/`write_file`, proto se průběh hlásí po fázích a dokončených
    souborech, ne po bajtových blocích; celkové hodnoty pocházejí z preflight
    průchodu stromem.
  - Chyba vrácená progress callbackem přenos kooperativně zruší: staging se
    uklidí a zdroj i původní cílový soubor zůstanou nedotčené. Callback se
    volá před zápisem (Scanning/Copying), po každém souboru, před ověřením,
    před instalací a před smazáním zdroje. Po ověřené instalaci cíle už se
    zrušení netýká již hotové kopie; chyba před smazáním zdroje vrátí chybu
    a ověřený cíl ponechá.
  - `crates/tui/src/transfer_worker.rs` definuje `TransferTask`,
    `TransferHandle`, `TransferUpdate::{Progress, Finished}`,
    `TransferOutcome::{Completed, Cancelled, Failed}` a `spawn_transfer`.
    Worker běží ve jménem `rcommander-transfer` vlákně, průběh posílá přes
    `mpsc` kanál a `cancel()`/zahození handle nastaví atomický příznak.
    Zrušení nebo uzavřený kanál se projeví při nejbližší aktualizaci
    průběhu; worker pak zavolá úklid přes transfer layer a pošle `Finished`.
  - `App` získává `TransferDisplay` (`label`, `progress`, `outcome`,
    `summary()`, `error()`), pending požadavek a metody
    `request_transfer`/`take_transfer_task`/`begin_transfer`/
    `apply_transfer_update`/`finish_transfer_failure`. Event loop spouští
    worker a odebírá aktualizace neblokujícím `try_recv`, takže vstup UI
    běží dál; `ui.rs` kreslí průběh a chybový stav do stavového řádku.
    Uživatelské napojení vzdálených připojení na akce/paletu není součástí
    tohoto úkolu (fronta a napojení přijdou později). **Audit 2026-12-23
    (ADR-050):** bez tohoto napojení nemá `App::request_transfer`
    produkčního volajícího a worker je dostupný jen testům, proto je E6-T06
    veden jako částečný TODO a plná akceptace vyžaduje E6-T08.
- **Důsledky:** Průběh je poctivý vůči celo-souborovému backend API a
  zrušení/chyba nemohou poškodit původní cíl ani ztratit zdroj. Budoucí
  streamingové API může zvýšit granularitu průběhu uvnitř velkých souborů
  bez změny typu `TransferProgress`. Fronta, souběh více přenosů a
  pozastavení/resume zůstávají etapě 7.
- **Ověření:** `crates/fs-remote` testuje průběh (fáze, celkové a přenesené
  bajty, monotonicita) a zrušení během kopie i před instalací s úklidem a
  zachováním cíle/zdroje. `crates/tui` testuje worker na pozadí, průběh a
  dokončení, zrušení se zachováním cílového i zdrojového souboru a úklidem
  dočasných jmen, reakci UI na vstup během blokovaného přenosu, spuštění
  přes event-loop helpery a vykreslení průběhu a chybového stavu. Povinné
  kontroly prošly; `cargo test --workspace` 896 testů, 0 selhalo,
  6 ignorovaných.


## ADR-049 — Akceptace etapy 6 a dokumentovaná omezení vzdálených systémů

- **Datum:** 2026-12-23
- **Stav:** přijato, upřesněno ADR-050 a ADR-051
- **Kontext:** E6-T07 (funkce 108–110, 112–113, 120–124, 128–129) má ověřit
  scénář 6 z `SPEC.md` §7 (FTP/FTPS, SFTP klíčem i agentem, SMB, přenos
  oběma směry, přerušení nepoškodí původní cíl), zdokumentovat profily,
  klíčenku, ověřování certifikátů/host keys, schopnosti backendů a spouštění
  volitelných síťových integračních testů a uzavřít etapu 6.
- **Rozhodnutí:**
  - Scénář 6 je offline ověřen dvěma novými testy v
    `crates/fs-remote/src/ftp/tests.rs`
    (`scenario_6_plain_ftp_transfers_both_ways_and_preserves_target_on_interruption`
    a `scenario_6_ftps_transfers_both_ways_and_preserves_target_on_interruption`)
    proti dvěma nezávislým in-process loopback serverům: přenos mezi servery
    oběma směry, kooperativní zrušení před instalací a simulované selhání
    `STOR` musí ponechat původní cílový soubor beze změny a uklidit dočasná
    data. Live SFTP integrační test je rozdělen na klíčový a ssh-agentový
    `#[ignore]` roundtrip (oba směry, kolizní zápis bez `replace` zachová
    cíl); agent test se přeskočí bez `SSH_AUTH_SOCK`.
  - `docs/security.md` obsahuje společnou tabulku volitelných síťových testů
    (příkazy, proměnné prostředí, chování bez nich), matici ověření scénáře
    6, stav prostředí a známá omezení; `docs/architecture.md` přidává
    tabulku schopností backendů; `README.md` a `tests/fixtures/README.md`
    popisují stav etapy 6 a skutečnost, že v repozitáři nejsou žádné síťové
    fixtures, reálné servery, klíče ani tajné údaje.
  - Jako známá omezení etapy 6 se dokumentují: chybějící uživatelské
    napojení vzdálených připojení a profilů do TUI (knihovní API
    `resolve_profile`/`connect_profile` a transfer worker existují), jen
    explicitní FTPS, SFTP/SMB bez atomického rename/chmod/chown/symlinků/
    resume, SMB jen pojmenované účty bez DFS/reconnectu a bez vynucení
    šifrování, průběh po fázích/souborech (ne bajtových blocích) a fronta
    přenosů, pauza a resume až v etapě 7.
  - Volitelné live testy se nikdy nespouštějí proti produkčním serverům.
    V prostředí nejsou dostupné `sshd`, `smbd`/`smbclient`/`smbpasswd` ani
    izolovaná Secret Service, takže SFTP (klíč/agent), SMB a skutečný keyring
    roundtrip neběžely; to je zaznamenané v `TASKS.md` a `PROGRESS.md`,
    nikoli vydáváno za úspěšný běh.
- **Důsledky:** Etapa 6 byla v E6-T07 uzavřená s poctivě popsanými
  omezeními a bez falešně označených live testů. Před ruční akceptací na
  jiném stroji je nutné spustit volitelné testy podle `docs/security.md`
  v izolovaném prostředí. **Audit 2026-12-23 (ADR-050) však zjistil, že
  chybějící uživatelské napojení není jen „mimo rozsah“, ale brání plné
  akceptaci E6-T06 v běžící aplikaci:** etapa je proto vedena jako `DONE
  s výhradou`, E6-T06 jako částečný TODO a napojení jako E6-T08 TODO.
  Fronta přenosů, pauza a resume zůstávají etapě 7.
- **Ověření:** `cargo fmt --all -- --check`, `cargo check --workspace
  --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace` (898 testů, 0 selhalo, 7 ignorovaných: 2 FTP,
  2 SFTP, 1 SMB, 2 klíčenka) a `cargo build --release` prošly.

## ADR-050 — Audit etapy 6: částečná akceptace, oprava stavu a počtů

- **Datum:** 2026-12-23
- **Stav:** přijato, výhrada vyřešena ADR-051
- **Kontext:** Uživatel před pokračováním na etapu 7 požadoval ověřit, že
  etapa 6 je skutečně hotová a že stav v Markdown souborech odpovídá
  reálnému kódu. Audit porovnal `SPEC.md` §3.6, §7 a §8 s workspace a s
  `TASKS.md`, `PROGRESS.md`, `README.md`, `docs/architecture.md`,
  `docs/security.md` a `docs/decisions.md`.
- **Zjištění:**
  - Vzdálené backendy (FTP/FTPS, SFTP, SMB), profily s klíčenkou, přenosy
    mezi servery (`crates/fs-remote/src/transfer.rs`) a transfer worker
    (`crates/tui/src/transfer_worker.rs`) existují a mají offline testy.
    Zakázané funkce 111 (SCP) a 114–119 nejsou implementované a funkce 127
    také ne.
  - **Zásadní rozpor:** `crates/app` nezávisí na `rcommander-fs-remote`,
    TUI používá jediný lokální backend a `App::request_transfer` se
    v produkčním kódu nevolá (jediný volající je test
    v `crates/tui/src/lib.rs`). Neexistuje produkční akce, paleta ani
    dialog pro výběr profilu, připojení vzdáleného backendu nebo spuštění
    přenosu na pozadí. Funkce 108–110, 113, 120, 124, 128 a 129 jsou proto
    uživatelsky dostupné jen z knihovny/testů. E6-T06 tím nesplňuje plnou
    akceptaci a etapa 6 nemůže být bez výhrady uzavřená.
  - Zastaralé/nesprávné počty v dokumentaci: E6-T01 uváděl 13 FTP/FTPS
    testů (celkem 17), skutečnost po E6-T07 je 15 FTP/FTPS testů (celkem 19
    s 4 `common`); E6-T02 uváděl 1 ignorovaný SFTP integrační test,
    skutečnost jsou 2 (klíčovým souborem a přes ssh-agent); E6-T05 měl
    chybně připojený počet FTP testů.
  - `streaming = true` v tabulce schopností bylo třeba zpřesnit: označuje
    proudové operace uvnitř backendů, ale `FileBackend::read_file`/
    `write_file` a `transfer_entry` jsou celosouborové, takže průběh je po
    fázích a dokončených souborech, ne po bajtových blocích.
- **Rozhodnutí:**
  - Etapa 6 se vede jako **`DONE s výhradou`** (stejný princip jako výhrady
    etapy 2). E6-T06 se mění z `DONE` na **TODO (částečná implementace)**
    a přidává se **E6-T08 (TODO)** — napojení vzdálených připojení, profilů
    a přenosů na pozadí do `rcommander-app`/TUI včetně akcí, palety,
    průběhu, chyb a zrušení.
  - `PROGRESS.md`, `TASKS.md`, `README.md`, `docs/architecture.md`,
    `docs/security.md` a ADR-048/049 se srovnávají se skutečným stavem
    kódu: opravené počty testů, dvě SFTP integrační testy, přesná
    terminologie `streaming`, výslovné uvedení chybějícího uživatelského
    napojení a stavu `DONE s výhradou`.
  - Live síťové testy (FTP/FTPS, SFTP klíč/agent, SMB, skutečný keyring)
    zůstávají `#[ignore]` a v tomto prostředí neběžely (`sshd`, `smbd`/
    `smbclient`/`smbpasswd`, izolovaná Secret Service nejsou dostupné);
    offline část scénáře 6 je pokrytá loopback FTP/FTPS testy, fake-seam
    SMB testy a SFTP `known_hosts`/validačními testy.
  - Etapa 7 se bez výslovného rozhodnutí uživatele nezačíná. Uživatel má
    dvě možnosti: dokončit E6-T08 (a tím plnou akceptaci E6-T06), nebo
    výslovně přijmout výhradu a schválit etapu 7.
- **Důsledky:** Stav v Markdown souborech odpovídá kódu a nic není
  vydáváno za hotové bez pokrytí. Knihovní implementace zůstává použitelná
  a otestovaná; běžící binárka však vzdálené systémy zatím nenabízí.
- **Ověření:** Po úpravách dokumentace budou spuštěny povinné kontroly
  (`cargo fmt --all -- --check`, `cargo check --workspace --all-targets`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`, `cargo build --release`) a jejich výsledek
  zaznamenán v `PROGRESS.md`. Kód se v rámci auditu neměnil.


## ADR-051 — Napojení vzdálených připojení, profilů a přenosů do aplikace/TUI

- **Datum:** 2026-12-24
- **Stav:** přijato
- **Kontext:** E6-T08 vznikl po auditu ADR-050, protože vzdálené backendy,
  profily, klíčenka a transfer worker byly hotové jen v knihovnách. Běžící
  aplikace neměla způsob, jak načíst `[connections] profiles`, připojit
  vybraný profil do panelu ani spustit přenos na pozadí s průběhem a
  zrušením. Akceptace E6-T08 vyžaduje produkční volající
  `App::request_transfer`, bezpečné chyby bez tajných údajů, respektování
  `Capabilities` a offline testy bez reálných serverů.
- **Rozhodnutí:**
  - `crates/app/src/main.rs` předává načtenou konfiguraci včetně
    `[connections]` v `ShellOptions.config` a produkční `rcommander_tui::run`
    používá `SystemProfileConnector` (`connect_profile` + `SystemKeyring`).
    `crates/app` tak nepotřebuje přímou závislost na `rcommander-fs-remote`;
    TUI zůstává vlastníkem backend routingu i připojení.
  - `crates/tui/src/remote.rs` zavádí `ProfileConnector`, `BackendRouter` a
    `PanelBackends`: každý panel má přiřazený lokální nebo připojený vzdálený
    backend a připojené backendy se znovu použijí podle názvu profilu.
    Testovací `FakeRemoteBackend` a fake `ProfileConnector` umožňují plné
    offline ověření bez sítě a bez klíčenky.
  - Nová akce `ShowConnections` (`Alt+K`, v keymapě, paletě, konfiguraci a
    `config.example.toml`) otevře dialog uložených profilů. Připojení běží
    v pracovním vlákně; TUI zůstává responzivní, výsledek se aplikuje až po
    úspěchu a při chybě panel zůstane na původním backendu. Úspěch přepne
    panel na vzdálenou cestu `/`, vyčistí zastaralý journal/batch-rename
    stav a načte výpis; chyby jsou bezpečné a neobsahují hesla ani účty.
  - `CopyToOtherPanel` (`Alt+Shift+D`) a přesun `Move` mezi rozdílnými
    backendy vytvoří `TransferTask` a předají jej `spawn_transfer`;
    `transfer_entry_with_progress` zajišťuje ověřenou kopii, bezpečnou
    náhradu a kooperativní zrušení. Stejný backend používá přímou metodu
    backendu (kopie v dialogu, přesun v rámci backendu). `CancelTransfer`
    (`Alt+Shift+X`) požádá worker o zrušení. Existující cíl bez nahrazení
    transfer odmítne a zachová zdroj i původní cíl; fronta přenosů zůstává
    etapě 7.
  - Vzdálené panely odmítají lokální otevření, editor, spuštění, rychlý
    náhled, hledání a archivy s vysvětlujícím oznámením. Operace závislé na
    schopnostech (`create_symlink`, `create_hardlink`, `chmod`, `chown`)
    kontrolují `Capabilities` před zápisem a vrací `CoreError::Unsupported`
    s názvem operace; přenosy ověřují schopnosti cíle preflightem.
  - Klávesy zůstávají v `[keybindings]`, výchozí profil dál nepoužívá
    F1–F10 a všechny nové akce jsou v příkazové paletě.
- **Důsledky:** Funkce 108–110, 113, 120–124, 128 a 129 jsou uživatelsky
  dostupné z běžící aplikace. Etapa 6 je tím uzavřená bez výhrady
  k uživatelskému napojení; volitelné live SFTP/SMB/keyring testy zůstávají
  `#[ignore]` kvůli prostředí bez serverů a izolované klíčenky. Etapa 7
  (fronty, pauza/resume, úplné read-only 198) se bez schválení nezačíná.
- **Ověření:** `crates/tui/src/lib.rs` přidává 8 offline testů (profily
  z akce i palety, asynchronní připojení a navigace, chyba připojení a
  chybějící profily, omezení vzdáleného panelu a `Capabilities`, kopie
  z palety přes background worker, zrušení se zachováním zdroje a
  responzivitou UI, přesun mezi backendy včetně selhání, přenos mezi dvěma
  profily), `crates/tui/src/ui.rs` test vykreslení dialogu a označení panelu
  a `crates/app/tests/config_diagnostics.rs` test načtení profilů bez
  citlivých údajů. Povinné kontroly prošly (`cargo test --workspace`: 908
  testů, 0 selhalo, 7 ignorovaných; release build bez varování).

## ADR-052 — Model fronty operací a stavy (E7-T01)

- **Datum:** 2026-12-24
- **Stav:** přijato
- **Kontext:** E7-T01 (funkce 184) vyžaduje frontu operací se stavy
  `Queued -> Running -> Completed/Failed/Cancelled` a `Paused -> Running`,
  která běží mimo render smyčku a výsledky doručuje kanálem. Zároveň musí být
  znovupoužitelná pro přenosy v TUI bez rozbití stávajícího
  `spawn_transfer`/`TransferHandle` API a testů z etapy 6.
- **Rozhodnutí:**
  - `crates/core/src/queue.rs` definuje `OperationId`, typovaný
    `OperationState`, `OperationRecord::transition_to` s `TransitionError`
    (neplatný přechod record nemění), `OperationOutcome<O>`,
    `QueueEvent<P,O>` (`StateChanged`/`Progress`/`Finished`) a `QueueError`.
    Povolené přechody jsou `Queued -> Running/Cancelled`,
    `Running -> Paused/Completed/Failed/Cancelled`,
    `Paused -> Running/Completed/Failed/Cancelled`; terminální stavy jsou
    konečné.
  - `OperationQueue<P,O>` spravuje vlastní manažerské vlákno a nejvýše
    `max_concurrency` pracovních vláken. Příkazy (submit/pause/resume/cancel/
    shutdown) jdou kanálem do manažera; události se vrací kanálem a čtou se
    neblokujícím `try_recv` nebo `recv_timeout`, takže volající/render smyčka
    nikdy nečeká na dokončení úlohy. Pořadí úloh se stejnou prioritou drží
    `VecDeque`; chyba nebo panika jednoho úkolu je izolovaná a převede se na
    `Failed` s bezpečnou zprávou.
  - `JobContext::checkpoint` je kooperativní bod na bezpečné hranici dat:
    při pauze blokuje jen pracovní vlákno (condvar), po zrušení vrátí
    `OperationCancelled`. Zrušení čekající úlohy ji odstraní z fronty bez
    spuštění; běžící/pauznutá úloha se označí cancelled a manažer výsledek
    označí `Cancelled`, jakmile worker skončí. Data ani cílový soubor se při
    zrušení nemažou/needitují mimo stávající bezpečný staging přenosu.
  - `crates/tui/src/transfer_worker.rs` obaluje `OperationQueue` do
    `TransferQueue` (submit/pause/resume/cancel/try_recv/recv_timeout) a
    worker volá `JobContext::checkpoint` v každém progress callbacku.
    Přenosy běží výchozí počet jednoho slotu; napojení
    `[transfers] concurrency` na `with_concurrency` a uživatelské
    pauza/resume patří E7-T02/E7-T03. Původní `spawn_transfer` a
    `TransferHandle` zůstávají jako kompatibilní obal nad frontou.
  - `App` nahrazuje jediný `pending_transfer` frontou
    `VecDeque<TransferTask>`, eviduje `TransferQueueItem` (id/label/state)
    pro všechny neterminální operace, aplikuje `QueueEvent` bez blokování
    a stavový řádek vykresluje počty paused/queued. Event loop používá
    `run_pending_transfers`, `poll_transfer_queue_cancel` a
    `poll_transfer_queue_updates`; staré single-transfer helpery zůstávají
    jen `#[cfg(test)]` pro stávající testy.
- **Důsledky:** Fronta operací je testovatelná v `core` bez terminálu a sítě;
  TUI přenosy jsou řazené, izolují chyby a zůstávají responzivní. Uživatel
  zatím nemá klávesu pro pauzu/resume přenosu a backendy nenabízejí skutečný
  resume (žádné falešné tvrzení) — to řeší E7-T02. Paralelní přenosy jsou
  v modelu připravené (test souběhu v core), ale produkční TUI používá jeden
  slot až do napojení konfigurace v E7-T03. `SPEC.md` zůstává nezměněn.
- **Ověření:** 6 unit testů v `crates/core/src/queue.rs` (typované přechody
  a chyby, pořadí a doručení výsledků kanálem, chybový stav a pokračování
  dalších úloh, zrušení čekající i běžící úlohy, pauza/resume na checkpointu,
  omezený souběh), 1 TUI test více přenosů v pořadí včetně chybového stavu
  a responzivity UI během blokovaného I/O a 1 render test stavového řádku.
  Povinné kontroly prošly (`cargo test --workspace`: 916 testů, 0 selhalo,
  7 ignorovaných; release build bez varování).

## ADR-053 — Pozastavení a pokračování přenosu (E7-T02)

- **Datum:** 2026-12-24
- **Stav:** přijato
- **Kontext:** E7-T02 (funkce 125, 126, 185, 186) vyžaduje uživatelské
  pozastavení a pokračování přenosu a bezpečné obnovení přerušeného přenosu
  jen tam, kde to backend skutečně podporuje. Vestavěné backendy (lokální,
  FTP/FTPS, SFTP, SMB) poctivě hlásí `Capabilities::resume = false`; živá
  pauza přitom nesmí simulovat backendový resume, poškodit existující cíl
  ani ztratit zdroj.
- **Rozhodnutí:**
  - Živá pauza a pokračování jsou kooperativní pozastavení **téže běžící
    operace** ve frontě: `Action::PauseTransfer` (`Alt+Shift+S`) a
    `Action::ResumeTransfer` (`Alt+Shift+R`) jsou v keymapě, validaci,
    ukázkové konfiguraci a příkazové paletě. `App` drží požadavek na
    pauzu/resume, event loop jej neblokujícím způsobem předá
    `TransferQueue::{pause,resume}` a požadavek se zruší při dokončení
    operace nebo při zrušení přenosu.
  - `App` rozlišuje stavy `Running`/`Paused`/`Queued` a vrací srozumitelná
    oznámení (`Pausing transfer …`, `Transfer … paused at a safe checkpoint;
    staging is preserved.`, `Transfer … resumed.`) i pro neplatné akce bez
    běžícího nebo pozastaveného přenosu. `active_transfer_id` zahrnuje
    running i paused; stavový řádek dál vykresluje paused/queued počty.
  - Worker volá `JobContext::checkpoint` v každém progress callbacku.
    Při pauze se zastaví čtení dalších souborů a worker blokuje jen své
    vlákno; staging v cílové složce zůstává izolovaný a existující cíl se
    nemění. Resume pokračuje od dalšího checkpointu ve stejné operaci.
    Chyba uprostřed přenosu nebo zrušení staging uklidí a zachová zdroj
    i původní cíl (ověřeno testy).
  - `rcommander_fs_remote::ensure_resume_supported(source, destination)`
    ověří `Capabilities::resume` obou backendů a při chybějící schopnosti
    vrátí `CoreError::Unsupported` s názvem chybějící strany (`source`/
    `destination`) a operací `resume interrupted transfer`, aniž by změnil
    data. Obnovení přerušeného přenosu po ukončení procesu/chybě se smí
    provést jen po úspěšné kontrole; vestavěné backendy jej proto odmítnou
    a nic nesimulují. Živé un-pause tento backendový příznak nepotřebuje,
    protože nejde o restart přerušeného přenosu.
- **Důsledky:** Uživatel může přes TUI bezpečně pozastavit a pokračovat
  běžící přenos na pozadí bez ohledu na typ backendu, aniž by byl cíl
  poškozen nebo byl simulován nepodporovaný restart. Skutečný backendový
  resume zůstává budoucností až do implementace backendu, který jej bezpečně
  umí; do té doby `ensure_resume_supported` vrací srozumitelnou chybu.
  Paralelní limit `transfers.concurrency` a ověření integrity zůstávají
  E7-T03/E7-T04. `SPEC.md` zůstává nezměněn.
- **Ověření:** `crates/fs-remote/src/transfer.rs` přidává test
  `interrupted_resume_is_refused_without_mutating_target_or_source`
  (odmítnutí bez `resume`, chybějící source/destination, kladný případ);
  `crates/tui/src/transfer_worker.rs` testy
  `pause_stops_further_files_and_resume_completes_without_damaging_target`
  a `failure_in_the_middle_of_queued_transfer_preserves_target_and_source`;
  `crates/tui/src/lib.rs` test
  `pause_and_resume_actions_control_queued_transfer_without_damaging_target`;
  `crates/tui/src/app.rs` test
  `pause_and_resume_requests_follow_queue_state_and_explain_invalid_states`;
  keymap/palette/example-config testy ověřují nové akce a zkratky. Povinné
  kontroly prošly (`cargo test --workspace`: 921 testů, 0 selhalo,
  7 ignorovaných; release build bez varování).

## ADR-054 — Omezené paralelní kopírování (E7-T03)

- **Datum:** 2026-12-25
- **Stav:** přijato
- **Kontext:** E7-T03 (funkce 187) vyžaduje, aby souběžné přenosy řídil
  validovaný limit `transfers.concurrency`, žádná operace ho nepřekročila a
  chyba jedné kopie nepoškodila ostatní ani zdroj.
- **Rozhodnutí:**
  - `App::transfer_concurrency` vrací `Transfers::concurrency` (s dolní
    pojistkou 1) z validované konfigurace a produkční event loop vytváří
    `TransferQueue::with_concurrency(app.transfer_concurrency())` místo
    výchozí jednoslotové fronty. Konfigurace 1–16 je validována již při
    načtení (`MAX_CONCURRENCY`), hodnota mimo rozsah je chyba konfigurace.
  - Limit hlídá manažerské vlákno `OperationQueue`: při plném obsazení
    zůstává další přenos ve stavu `Queued`, dokud se neuvolní pracovní slot.
    Každý přenos má vlastní staging v cílové složce a nezávislý výsledek;
    chyba, zrušení nebo pauza jednoho úkolu neovlivní ostatní.
  - `config.example.toml` dokumentuje rozsah `1..=16` a význam hodnoty.
    `spawn_transfer` zůstává kompatibilním single-transfer obalem nad
    frontou.
- **Důsledky:** Paralelní kopírování je v TUI skutečně řízené konfigurací,
  zůstává bezpečné díky existujícímu stagingu a ověřování v přenosové vrstvě
  a chybový stav jednoho přenosu je izolovaný. Ověření integrity po kopii
  pro samostatné volání včetně testů pokryje E7-T04. `SPEC.md` zůstává
  nezměněn.
- **Ověření:** `crates/tui/src/transfer_worker.rs` testy
  `configured_concurrency_runs_at_most_two_transfers_at_once` (třetí přenos
  čeká na uvolnění slotu, výsledky všech tří jsou správné, dočasná data
  nezbývají) a `a_failed_parallel_transfer_does_not_damage_others_or_sources`
  (chyba jednoho přenosu zachová jeho původní cíl i zdroj, ostatní přenosy
  pokračují a uklidí staging); `crates/tui/src/app.rs` test
  `transfer_concurrency_comes_from_validated_configuration`. Povinné
  kontroly prošly (`cargo test --workspace`: 924 testů, 0 selhalo,
  7 ignorovaných; release build bez varování).

## ADR-055 — Ověření integrity po kopírování (E7-T04)

- **Datum:** 2026-12-25
- **Stav:** přijato
- **Kontext:** E7-T04 (funkce 188) vyžaduje interní ověření dokončené kopie
  před nahrazením cíle nebo odstraněním zdroje. Samostatný nástroj SHA-256
  (funkce 048) je podle `SPEC.md` zakázaný, takže ověření musí být součástí
  aplikace a vycházet z přímého porovnání dat.
- **Rozhodnutí:**
  - `rcommander_fs_local::copy::verify_copy` je interní funkce (bez externího
    procesu a bez hashovací utility), která bez následování symlinků ověří
    typy, velikosti a obsah souborů po blocích, strukturu adresářů a cíle
    symbolických odkazů. Chybějící položka nebo neshoda vrací
    `CoreError::Io` s `ErrorKind::InvalidData` a přesnou cestou; chyba čtení
    zdroje/cíle propaguje původní `Io` s přesnou cestou.
  - Lokální `copy_entry` zapisuje do stagingu a před instalací volá
    `verify_copy`; při neshodě staging uklidí a existující cíl zůstane
    nedotčen. Stejné ověření používá přesun mezi soubory/disky před
    odstraněním zdroje a existující backendové ověření `fs-remote` pro
    přenosy mezi backends zůstává zachované.
  - Ověření porovnává celý obsah souborů, nikoli jen velikost nebo časová
    razítka, aby zachytilo i poškození stejné velikosti.
- **Důsledky:** Lokální kopie a přesuny jsou bezpečnější bez nových
  závislostí a bez zakázaného nástroje SHA-256; cena je opakované čtení
  zdroje a cíle během ověření, což odpovídá požadavku na bezpečnost dat.
  Chování zůstává kompatibilní s `FileBackend` a `SPEC.md` se nemění.
- **Ověření:** `crates/fs-local/src/copy.rs` přidává 7 unit testů
  (`matching_copy_passes_internal_verification`,
  `verification_detects_same_size_corruption_and_truncation`,
  `verification_detects_missing_entries_and_type_changes`,
  `verification_detects_symlink_target_changes`,
  `verification_reports_target_read_errors_with_the_exact_path`,
  `mismatched_staged_file_keeps_existing_target_and_cleans_staging`,
  `mismatched_staged_directory_keeps_existing_target_and_cleans_staging`).
  Povinné kontroly prošly (`cargo test --workspace`: 931 testů, 0 selhalo,
  7 ignorovaných; release build bez varování).

## ADR-056 — Synchronizace adresářů (E7-T05)

- **Datum:** 2026-12-25
- **Stav:** přijato
- **Kontext:** E7-T05 (funkce 047, 189, 190) vyžaduje porovnat a
  synchronizovat adresáře podle schváleného plánu s přesnými cestami a typy
  změn, před destruktivní změnou vždy zobrazit plán a vyžádat potvrzení.
  Obousměrná synchronizace (funkce 191) je podle `SPEC.md` zakázaná a
  zůstává nedostupná.
- **Rozhodnutí:**
  - `crates/search/src/compare.rs` přidává jednosměrný `SyncDirection`
    (`LeftToRight`/`RightToLeft`), typové `SyncChangeKind::{Copy, Update,
    Delete}`, `SyncAction` s přesnými `PathBuf` zdroje a cíle, `SyncConflict`
    a `SyncPlan`. `plan_sync_directories` oba kořeny zvaliduje, odmítne
    překrývající se adresáře, prochází oba stromy deterministicky podle
    raw bajtů jmen, nikdy nenásleduje symlinky a pravidelné soubory porovnává
    po bajtech. Speciální soubory, neshody typů a nečitelné položky skončí
    jako konflikt nebo chyba a znepřístupní spuštění plánu;
    `bidirectional_sync_available()` vrací `false`.
  - `crates/tui/src/sync_dialog.rs` drží fáze `Review` a `ConfirmDelete`.
    Plán s konfliktem/chybou nelze potvrdit. Plán s trvalým mazáním vyžaduje
    první Enter pouze k otevření samostatného potvrzení se seznamem přesných
    cílových cest a teprve druhý Enter vrací `Apply`; `Esc` v obou fázích
    zavře dialog bez změny dat.
  - `crates/tui/src/sync_worker.rs` plánuje i provádí na pozadí (kanál +
    vlákno). Provádění jde přes `FileBackend`: `Copy` volá `copy(..., false)`,
    `Update` `copy(..., true)` (staging a ověření integrity backendu zachovají
    původní cíl při selhání), `Delete` volá `remove_entry` s rekurzivním
    příznakem. Neaplikovatelný plán nebo plán s mazáním bez explicitního
    potvrzení executor odmítne před prvním zápisem; první chyba další akce
    zastaví a oznámí přesnou akci a cestu.
  - TUI akce `SynchronizeDirectories` (`Alt+Y` v keymapě, paletě, validaci a
    `config.example.toml`) vezme aktivní lokální panel jako zdroj a druhý
    jako cíl. Synchronizace je dostupná jen pro dva lokální panely různého
    adresáře, read-only režim ji odmítne a probíhající synchronizace nejde
    spustit dvakrát. Po dokončení se oba panely znovu načtou. `SPEC.md`
    zůstává nezměněn.
- **Důsledky:** Uživatel získá bezpečnou jednosměrnou synchronizaci
  s revizí celého plánu a dvoufázovým potvrzením mazání, bez blokování TUI;
  obousměrná synchronizace ani tiché přepisování bez potvrzení neexistují.
  Synchronizace je zatím omezená na lokální backendy, protože plánování
  čte přímo lokální cesty; vzdálené panely jsou poctivě odmítnuty.
- **Ověření:** `crates/search/src/compare.rs` testy
  `sync_plan_lists_exact_paths_and_typed_changes`,
  `sync_plan_reports_conflicts_and_refuses_unsafe_roots` a
  `sync_plan_handles_symlinks_without_following_them`;
  `crates/tui/src/sync_dialog.rs` 4 testy fází a potvrzení;
  `crates/tui/src/sync_worker.rs` 6 testů (jednosměrná synchronizace,
  konflikt bez změny, potvrzení/odmítnutí mazání, chyba uprostřed se
  zachováním cíle, symlinky bez následování, doručení z worker vláken);
  `crates/tui/src/app.rs` 3 testy (dvoufázové potvrzení/odmítnutí mazání,
  konflikt/read-only/stejný adresář, směr zprava doleva a chybová hlášení);
  `crates/tui/src/ui.rs` test vykreslení přesných cest, typů změn, varování
  a potvrzovací fáze; rozšířené keymap/palette/example-config testy. Povinné
  kontroly prošly (`cargo test --workspace`: 948 testů, 0 selhalo,
  7 ignorovaných; release build bez varování).

## ADR-057 — Log operací bez tajných údajů a vynucený read-only režim (E7-T06)

- **Datum:** 2026-12-27
- **Stav:** přijato
- **Kontext:** E7-T06 (funkce 197, 198) vyžaduje strukturovaný log operací,
  který nikdy neobsahuje hesla, tokeny ani obsah souborů, a režim pouze pro
  čtení vynucený napříč lokálními i vzdálenými backendy, archivy, zápisovými
  akcemi aplikace i UI. Externí shell nebo programy spuštěné mimo aplikaci
  nelze z pozice procesu omezit, takže UI musí tento limit výslovně přiznat.
- **Rozhodnutí:**
  - `rcommander_core::oplog` zavádí typované `OperationKind`,
    `OperationStatus` (`Succeeded`/`Failed`/`Refused`), `OperationLogEntry`
    a `OperationLog` s omezenou kapacitou (256 záznamů). Záznam nese jen
    druh operace, stav, přesné cesty a detail; nemá pole pro obsah souborů
    ani přihlašovací údaje. `sanitize_operation_detail` před uložením/emisí
    rediguje hodnoty citlivých klíčů (`password`, `pass`, `token`, `secret`,
    `api_key`, ...), userinfo v URL, hlavičky `Authorization`/`Basic`/`Bearer`,
    řádky FTP `PASS` a bloky soukromých klíčů na `<redacted>`; emitované
    záznamy jdou přes `tracing::info!` se stejnými typovanými poli.
  - `rcommander_core::readonly::ReadOnlyBackend` obaluje libovolný
    `FileBackend`, deleguje čtení a schopnosti a každý zápis odmítne typovanou
    chybou `CoreError::ReadOnly { operation }` ještě před voláním vnitřního
    backendu. TUI `PanelBackends` obalí oba panely i nově připojené profily
    při `set_read_only(true)` (původní `base_panels` zůstávají pro
    `same_backend`); stav se nastavuje při startu z konfigurace a lze jej
    přepnout pro testy.
  - `App` odmítá zápisové akce a dialogy srozumitelným oznámením ještě před
    vytvořením požadavku a event loop znovu kontroluje i podstrčené/staré
    požadavky v `run_pending_*` (vytvoření souboru/adresáře, přejmenování,
    dávkové přejmenování a Undo, kopie, přesun, kopie do druhého panelu,
    mazání, symbolické/pevné odkazy, chmod/chown, archivní extrakce/tvorba/
    přidání, plánování i provádění synchronizace, fronta přenosů i jednotlivý
    přesun). Každé odmítnutí se zaloguje jako `Refused` s přesnými cestami.
  - Archivní čtení a test integrity zůstávají v read-only režimu povolené;
    zápisy do archivů se odmítnou před spuštěním workeru. `OpenKind::System`
    (`gio open`) zůstává povolený, protože jen předává cestu systémové
    asociaci; `OpenKind::Editor` a `OpenKind::Run` se odmítnou. Stavový řádek
    zobrazuje varování `READ-ONLY · external shells unrestricted`, aby bylo
    zřejmé, že aplikace nemůže omezit shell ani programy spuštěné mimo ni.
  - `SPEC.md` se nemění; obousměrná synchronizace 191 zůstává nedostupná a
    žádný nový crate ani závislost nebyla přidána (testovací
    `tracing-subscriber` už byl v dev-závislostech TUI).
- **Důsledky:** Read-only je vynucený ve dvou nezávislých vrstvách (backend
  decorator a UI/event loop), takže opomenutý UI guard nepropíše data, a log
  lze auditovat bez rizika úniku tajných údajů nebo obsahu souborů. Log je
  záměrně jen typovaný výstup přes `tracing`; perzistentní auditní soubor
  není součástí zadání. Omezení externích shellů mimo proces aplikace nelze
  technicky vynutit a UI to poctivě oznamuje.
- **Ověření:** `crates/core/src/oplog.rs` pokrývá sanitizaci hesel/tokenů,
  URL userinfo, autorizačních hlaviček, FTP `PASS` a soukromých klíčů,
  omezený kruhový log a emitované typované záznamy bez tajných údajů či
  obsahu; `crates/core/src/readonly.rs` ověřuje delegované čtení a odmítnutí
  každého zápisu. `crates/tui/src/remote.rs` ověřuje read-only obal pro
  lokální i připojený backend; `crates/tui/src/app.rs` obsahuje průřez
  všech zápisových akcí a zachycení logu bez hesel/obsahu; `lib.rs` testuje
  podstrčené požadavky (editor/spuštění odmítnuty, systémové otevření
  povolené, všechny typy zápisů, archivy, synchronizace a přenosy včetně
  logu `Refused`); `archive_worker.rs` ověřuje read-only archivní zápisy,
  povolený test integrity a log bez obsahu; `ui.rs` ověřuje varování a
  oznámení na stavovém řádku; `tests/acceptance.rs` ověřuje read-only
  archivní zápisy. Povinné kontroly prošly (`cargo test --workspace`:
  966 testů, 0 selhalo, 7 ignorovaných; release build bez varování).

## ADR-058 — Akceptační ověření scénáře 9 a přerušení přenosu ve frontě (E7-T07)

- **Datum:** 2026-12-27
- **Stav:** přijato
- **Kontext:** E7-T07 (funkce 047, 125–126, 184–190, 197–198) vyžaduje
  ověřit scénář 9 `SPEC.md` §7 (jednosměrná synchronizace nejprve zobrazí
  plán a nikdy bez výslovného potvrzení nemaže cíl), přerušení přenosu bez
  poškození cíle a responzivitu UI při čekající frontě a popsat limity.
  Dílčí jednotkové testy fronty, přenosů, integrity, synchronizace, logu
  a read-only režimu již existovaly z E7-T01 až E7-T06; chyběla jim společná
  akceptační cesta přes veřejné API TUI a aplikace.
- **Rozhodnutí:**
  - Do `crates/tui/tests/acceptance.rs` přidat dva integrační testy
    používající jen `tempfile` a veřejné rozhraní:
    `scenario_9_sync_reviews_plan_and_requires_explicit_delete_confirmation`
    a `interrupted_transfer_preserves_target_and_keeps_ui_responsive_with_queued_transfer`.
  - Scénář 9 projde `Action::SynchronizeDirectories` → plánovací worker →
    `SyncDialogPhase::Review` s přesnými cíli mazání; první `Enter` pouze
    otevře `ConfirmDelete` a nic nezmění, `Cancel` nechá oba adresáře beze
    změny, druhé potvrzení vytvoří `SyncApplyRequest` s
    `confirm_deletions = true` a worker provede kopii/aktualizaci/mazání
    přes ověřený staging, zatímco zdroj zůstane nedotčený.
  - Test přerušení použije testovací obal lokálního backendu se závorou ve
    čtení zdroje a `TransferQueue::with_concurrency(1)`: první přenos je
    `Running`, druhý `Queued`, event loop mezitím otevře a zruší paletu
    (responzivita), `CancelTransfer` zruší aktivní přenos, původní cílový
    soubor i zdroj zůstanou beze změny, dočasná data se uklidí a čekající
    přenos se dokončí.
  - Zdokumentovat scénář 9, frontu a její stavy, sync plán, read-only
    hranice a známá omezení v `README.md`, `docs/architecture.md`,
    `docs/security.md`, `TASKS.md` a `PROGRESS.md`; `SPEC.md` ani produkční
    kód se nemění, protože testy neodhalily vadu. Obousměrná synchronizace
    191 zůstává nedostupná, funkce 178/179 zakázané.
- **Důsledky:** Akceptační kritéria etapy 7 jsou ověřená end-to-end bez
  reálných uživatelských dat a síťových služeb. Test záměrně ověřuje
  dvoufázové potvrzení (první `Enter` a `Cancel` nesmí zapsat) a izolaci
  zrušeného přenosu od původního cíle i od čekající položky ve frontě.
  Omezení (pouze lokální panely, `resume = false`, průběh po fázích,
  read-only mimo proces aplikace, `#[ignore]` live testy) zůstávají
  popsaná a nejsou vydávána za hotové funkce.
- **Ověření:** `cargo test -p rcommander-tui --test acceptance` (8 testů)
  a následně povinné kontroly `cargo fmt --all -- --check`,
  `cargo check --workspace --all-targets`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace` (968 testů, 0 selhalo, 7 ignorovaných)
  a `cargo build --release`.

## ADR-059 — Vlastní akce, kontextové nabídky a asociace souborů (E8-T01)

- **Datum:** 2026-12-27
- **Stav:** přijato
- **Kontext:** E8-T01 (funkce 159–161) zavádí konfigurovatelné vlastní akce,
  vlastní kontextové nabídky a explicitní asociace souborů. Akce nesmí být
  shellový řetězec, cesty musí zůstat přesné včetně mezer, metaznaků a
  non-UTF8 bajtů, výchozí ovládání se nesmí změnit a systémová asociace
  MIME musí zůstat výchozí, dokud ji uživatel výslovně nepřepíše.
- **Rozhodnutí:**
  - `Config` rozšířit o `custom_actions: CustomActions`,
    `context_menus: ContextMenus` a `associations: Associations`; položky
    jsou `CustomAction { id, label, program, args }`, `ContextMenuItem
    { action, context }` a `FileAssociation { extension, action }`.
    `MenuContext` je `entry`/`file`/`directory`/`panel`. Validace odmítne
    prázdné/duplicitní/neplatné ID, prázdný nebo řídicí popisek, prázdný
    nebo řídicí program, řídicí argumenty, `{path}` v programu, více než
    jedno `{path}`, neznámou akci v menu/asociaci, duplicitní vazbu
    akce+kontext a prázdnou/tečkovanou/oddělovačovou/duplicitní příponu.
  - `Config::custom_action(id)` a
    `Config::association_action_for_path(path)` vyhledají akci podle ID,
    respektive podle přípony bez ohledu na velikost písmen; bez explicitní
    asociace vrací druhá metoda `None`, takže výchozí zůstává `gio open`.
  - V TUI zavést `Command::Action` a `Command::CustomAction(id)` a
    `CommandItem` s `display_line()`. Vlastní akce se přidají do palety
    (bez zkratky) a do kontextové nabídky podle kontextu za vestavěné
    položky; výchozí položky a jejich ovládání zůstávají zachované.
    `App::execute_command` sjednocuje obsluhu obou druhů položek. Vlastní
    akce cílí na aktuální položku nebo adresář aktivního panelu.
  - `open_current` ověří adresář, vzdálený panel a spustitelný soubor,
    poté výslovnou asociaci (ta má přednost před interní detekcí archivu
    i před GIO), jinak zachovat výchozí archiv/GIO chování. Vlastní akci
    na vzdáleném panelu a v read-only režimu odmítnout s oznámením.
  - `Launcher::run_custom_action` (a `FileLauncher::run_custom_action`)
    spustí program + `OsString` argumenty přes `std::process::Command`
    bez shellu, po ověření cesty a běhové validaci akce. `{path}` se
    nahradí přesnými bajty cesty nejvýše jednou; chybějící program,
    neznámá akce, neplatný program/argument, více placeholderů, relativní
    cesta a nenulový exit jsou typované `LaunchError`. Event loop
    `OpenKind::Custom` obnoví terminál před i po spuštění a loguje
    `OperationKind::CustomAction` (`Succeeded`/`Failed`/`Refused`) bez
    obsahu souborů.
  - `config.example.toml` dokumentuje nové sekce s prázdnými výchozími
    hodnotami a komentovanými příklady; žádná nová závislost, `SPEC.md`
    ani zakázané funkce 178/179 se nemění.
- **Důsledky:** Vlastní akce nelze vložit do shellu ani ztratit hranice
  argumentů; cesta zůstává `PathBuf`/`OsString` až k procesu. Explicitní
  asociace je vědomý přepis výchozího systému, ne tichá změna. Externí
  program nadále běží s oprávněními uživatele a aplikace ho nesandboxuje;
  read-only varování pro externí shell zůstává. Budoucí E8-T02 a další
  úkoly etapy 8 nejsou tímto rozhodnutím zahájeny.
- **Ověření:** `crates/config/src/model.rs` a `tests/example_config.rs`
  pokrývají parsování, výchozí hodnoty, validaci a lookup asociací;
  `crates/tui/src/{palette,ui}.rs` vlastní položky, kontexty a vykreslení;
  `crates/tui/src/app.rs` výběr cíle, přednost asociací, výchozí GIO/archiv,
  read-only a vzdálené odmítnutí; `crates/app/src/launch.rs` falešné
  programy s mezerami, metaznaky, non-UTF8 cestou a chybami;
  `crates/tui/src/lib.rs` logování a read-only odmítnutí. Povinné ověření
  odhalilo časovou podmínku mezi `OperationQueue::cancel` a blokovaným I/O
  workerem (cíl mohl být po uvolnění brány commitnutý dřív, než manažer
  zrušení zpracoval); `cancel` nyní čeká na potvrzení manažera před
  návratem a core test ověřuje, že blokovaný job po uvolnění brány už
  necommitne. Povinné kontroly znovu prošly (`cargo test --workspace`:
  988 testů, 0 selhalo, 7 ignorovaných; `cargo build --release` bez
  varování).

## ADR-060 — Integrovaný příkazový řádek, historie a doplňování (E8-T02)

- **Datum:** 2026-12-28
- **Stav:** přijato
- **Kontext:** E8-T02 (funkce 165–168) zavádí příkazový řádek na spodním
  stavovém řádku, oddělenou historii příkazů a doplňování cest. Normální
  příkaz se nesmí stát shellovou interpolací; cesty včetně non-UTF8 bajtů
  musí zůstat přesné; shell musí být jen výslovná akce s read-only
  varováním; `Esc` i `Ctrl+C` musí vstup zrušit bez spuštění.
- **Rozhodnutí:**
  - Nový čistý modul `crates/tui/src/command_line.rs` drží řádek jako raw
    bajty (`Vec<u8>`) a nabízí editaci kurzoru, vkládání/mazání a `Tab`
    doplňování. `CommandHistory` je omezená paměťová historie (kapacita
    200, bez prázdných položek a po sobě jdoucích duplicit), zcela
    oddělená od `DirectoryHistory` panelů; `Up`/`Down` procházejí pouze
    historii příkazů a `Down` za nejnovějším obnoví rozdělaný text.
  - `parse_command` vrací `ParsedCommand::Program { program, arguments }`
    (program a argumenty jako `OsString`), nebo `ParsedCommand::Shell
    { script }` jen pro výslovný úvodní `!`. Bílé znaky oddělují
    argumenty; jednoduché uvozovky zachovají každý bajt, dvojité uvozovky
    povolí `\` escape, zpětné lomítko mimo uvozovky escapuje další bajt.
    Žádné proměnné, glóby, redirekce, roury ani substituty se
    neinterpretují. Prázdný příkaz, neuzavřená uvozovka, visící escape,
    NUL bajt a prázdný program jsou typované chyby, které ponechají řádek
    otevřený s oznámením a nic nespustí.
  - Doplňování `Tab` čte jen aktuální lokální adresář, pracuje nad raw
    bajty (`OsString`/`Vec<u8>`), skryté položky nabídne jen pro prefix
    začínající tečkou, společný prefix více kandidátů prodlouží, mezery
    a metaznaky escapuje zpětným lomítkem, non-UTF8 bajty vloží beze
    změny a nejednoznačnost/žádnou shodu ohlásí bez pádu.
  - `Action::CommandLine` je výchozím keymapě s vazbou `Alt+Shift+L`
    (50 výchozích vazeb), v paletě a v konfiguraci jako
    `[keybindings].command_line`; konflikt řeší stávající validační
    mechanismus. Stav `CommandLine` se vykresluje na spodním stavovém
    řádku (`Command:` / `Shell (explicit):`) s kurzorem, nápovědou
    a read-only varováním.
  - Během editace vlastní řádek klávesnici: `Enter` ověří syntaxi a předá
    `CommandRequest` event loopu; `Esc` i `Ctrl+C` vstup zruší bez
    spuštění a bez historie. `Ctrl+C` je v tomto režimu vědomá výjimka
    z globálního okamžitého ukončení; mimo editaci zůstává force-quit.
  - `Launcher::run_command` spustí program + `OsString` argumenty přes
    `std::process::Command` bez shellu, s volitelným pracovním adresářem
    (aktuální adresář aktivního lokálního panelu) a validací programu,
    argumentů (bez NUL) a cesty. `Launcher::run_shell_command` je vyhrazen
    pro explicitní `!` a předá skript jako jediný argument `sh -c`
    (testovatelný `sh` přes `with_shell_program` pod `#[cfg(test)]`).
    Chybějící program, neplatný argument a nenulový exit jsou typované
    chyby a zobrazí se jako oznámení.
  - V read-only režimu `App` příkaz odmítne ještě před zařazením,
    ponechá řádek uzavřený bez historie a zobrazí oznámení s
    `READ-ONLY · external shells unrestricted`; event loop znovu ověří
    požadavek. Vzdálený panel příkazový řádek odmítne. Běh řídí event
    loop: uvolní terminál před programem/shellem a obnoví jej po návratu
    i po chybě; výsledek se loguje jako `OperationKind::CommandLine` nebo
    `OperationKind::Shell` (`Succeeded`/`Failed`/`Refused`) bez obsahu
    souborů.
  - Bez nové závislosti; `SPEC.md` beze změny, funkce 178/179 zůstávají
    neimplementované. E8-T03 nebylo součástí tohoto rozhodnutí; jeho
    implementaci a ověření řeší samostatně ADR-061.
- **Důsledky:** Normální příkaz nemůže nechtěně projít shellem a ztratit
  hranice argumentů; shell je vždy viditelná explicitní volba s vlastním
  označením a logem. Historie příkazů neovlivňuje navigační historii
  adresářů. Externí programy a shell běží s oprávněními uživatele a aplikace
  je nesandboxuje; read-only varování toto omezení přiznává.
- **Ověření:** `crates/tui/src/command_line.rs` (parser, editace, historie,
  doplňování, escaping, non-UTF8 a chyby), `crates/tui/src/input.rs`
  (mapování kláves včetně `Esc`/`Ctrl+C`, šipek a `Tab`),
  `crates/tui/src/app.rs` (editace, zrušení, odeslání bez shellu, oddělená
  historie, doplnění s non-UTF8, neplatný příkaz, read-only/vzdálený/
  shellové požadavky), `crates/tui/src/ui.rs` (vykreslení spodního řádku),
  `crates/tui/src/lib.rs` (dispečink, logování, read-only odmítnutí),
  `crates/app/src/launch.rs` (přesné argumenty, pracovní adresář, chyby,
  explicitní shell), `crates/config` (vazba a konflikt). Povinné kontroly:
  `cargo fmt --all -- --check`,
  `cargo check --workspace --all-targets`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace` (1017 testů, 0 selhalo, 7 ignorovaných)
  a `cargo build --release`.

## ADR-061 — Interaktivní shell a terminál v adresáři (E8-T03)

- **Stav:** DONE po povinných kontrolách na Ubuntu (2026-12-28).
- **Rozsah:** Funkce 169, 170, 171 a 173. Výchozí shell se bere z
  `[external].shell`, jinak z `$SHELL`, s fallbackem na `/bin/sh`. Bash,
  Zsh a terminál jsou konfigurované jako program + argumenty.
- **Bezpečnost:** Program se spouští přímo přes `std::process::Command`.
  Aktivní cesta se nastaví jako pracovní adresář; `{path}` terminálu se
  nahradí v nejvýše jednom argumentu. TUI se před spuštěním uvolní a po
  návratu znovu inicializuje. Read-only režim akci odmítne a výsledek se
  zapíše do typovaného logu.
- **Ověření v kódu:** `crates/app/src/launch.rs` obsahuje testy falešných
  programů pro výběr shellu, argumenty, pracovní adresář, chyby i nenulový
  exit. `crates/tui/src/lib.rs` obsahuje PTY test obnovení terminálu po
  úspěchu a chybě. Všechny povinné kontroly prošly; `cargo test --workspace`
  hlásí 1 028 prošlých, 0 selhalo a 7 ignorovaných. Kompletní výstup je
  v `log-cargo.txt`.
- **Závislosti:** Bez nových crate.

## ADR-065 — Uložení poslední pracovní relace (E8-T07)

- **Datum:** 2026-12-28
- **Stav:** přijato
- **Rozsah:** Funkce 195–196 ukládají při normálním ukončení poslední
  dvojici absolutních cest panelů do `session.toml` vedle `config.toml`;
  při startu se obě cesty obnoví nezávisle.
- **Bezpečnost a přesnost:** Relace je samostatný soubor s oprávněním
  `0600`, zapisovaný přes dočasný soubor a atomické přejmenování. Každá
  cesta je uložena jako hexadecimální bajty, aby nedošlo ke ztrátě non-UTF8
  názvů. Relativní cesty a poškozené soubory se odmítnou. Neexistující nebo
  již neadresářová cesta se nahradí aktuálním adresářem a TUI zobrazí
  oznámení.
- **Důsledky:** Uložení nezasahuje do `config.toml` ani neobsahuje tajné
  údaje. Ukládá se pouze poslední dvojice při normálním ukončení; pád
  procesu poslední relaci nepřepíše.
- **Ověření:** `rcommander-config` testuje atomické uložení/načtení, přesnou
  non-UTF8 cestu, oprávnění `0600`, chybějící a poškozený soubor. TUI testuje
  přijetí existujícího adresáře a odmítnutí chybějící cesty. Bez nové
  závislosti.

## ADR-062 — Předání výběru externímu příkazu (E8-T04)

- **Stav:** DONE po povinných kontrolách na Ubuntu (2026-12-28).
- **Rozsah:** Funkce 174–176. Akce `RunCommandWithSelection` je dostupná
  z palety a má výchozí vazbu `Alt+Shift+F`. Otevře příkazový řádek a předá
  označené cesty jako samostatné argumenty; pokud nic označeno není, předá
  aktuální položku. Argumenty příkazu předcházejí cestám výběru.
- **Bezpečnost:** Program se spouští přímo přes `std::process::Command`.
  Cesty zůstávají `OsString`, takže mezery, metaznaky a non-UTF8 názvy
  nepřecházejí přes shell ani interpolaci. Explicitní `!` shell je v této
  akci odmítnut. Prázdný panel je odmítnut s oznámením a launcher omezuje
  příkaz na 1 024 argumentů před spuštěním. Read-only režim zachovává
  existující odmítnutí externích příkazů.
- **Ověření v kódu:** Testy v `crates/tui/src/app.rs` pokrývají aktuální
  položku, vícenásobný výběr včetně non-UTF8, prázdný panel a odmítnutí
  shellu; UI test ověřuje popisek. `crates/app/src/launch.rs` ověřuje limit
  argumentů. Společný regresní běh E8-T04 až E8-T07 prošel všemi povinnými
  kontrolami včetně workspace testů a release buildu.
- **Závislosti:** Bez nových crate.

## ADR-066 — Explicitní reload konfigurace v TUI (funkce 162)

- **Datum:** 2026-12-28
- **Stav:** implementováno; automatické integrační testy prošly na Ubuntu.
- **Rozhodnutí:** konfiguraci lze znovu načíst akcí `Reload configuration`
  v paletě nebo výchozí klávesou `Alt+Shift+U`. Po úspěchu se bez restartu
  aplikuje config i keymap a launcher obdrží novou konfiguraci. Při chybě
  validace nebo chybějícím souboru zůstává poslední platná konfigurace aktivní.
- **Důvod:** funkce 162 a scénář 7 `SPEC.md` požadují reload TOML za běhu;
  explicitní akce je předvídatelná a dovoluje uživateli nejprve soubor upravit.
- **Důsledky:** soubor se automaticky nesleduje. Reload neobnovuje panely,
  jak výslovně stanoví funkce 162. Ruční desktopový keypress průchod zůstává
  součástí neukončeného E9-T03.
- **Ověření:** `configuration_reload_tests` pokrývá změněnou keymapu bez
  restartu, neplatný TOML se zachováním předchozí konfigurace a chybějící
  cestu; celý workspace běh a release build prošly podle `log-cargo.txt`
  (commit `dcea801`).

## ADR-063 — Asynchronní Git status aktivního adresáře (E8-T05)

- **Stav:** DONE po společných kontrolách E8-T04 až E8-T07 na Ubuntu
  (2026-12-28).
- **Rozsah:** Funkce 177. Stav aktivního lokálního adresáře se zobrazuje
  ve stavovém řádku; automaticky se kontroluje při změně adresáře a dále
  každé tři sekundy. Git diff, commit, push a pull se nepřidávají.
- **Bezpečnost a chování:** Spouští se jen read-only `git status
  --porcelain=v1` přes `std::process::Command`; cesta je samostatný
  `OsString` argument. Porcelain se pouze testuje na prázdný/neprázdný
  výstup a názvy cest se nedekódují. Kontrola běží na worker threadu a
  výsledek se aplikuje jen pro stále aktivní adresář. UI rozlišuje čistý
  a změněný stav, chybějící program, adresář mimo repo a obecnou chybu.
- **Ověření v kódu:** `crates/tui/src/git_status_worker.rs` používá falešné
  Git skripty pro čistý/změněný stav, chybějící program, chybu, non-UTF8
  argument a asynchronní kanál. `crates/tui/src/app.rs` ověřuje odmítnutí
  zastaralého výsledku; `crates/tui/src/ui.rs` vykreslení. Následný společný
  workspace běh prošel; testy potvrzují čistý/změněný stav, chybu i chybějící
  Git, non-UTF8 cestu a asynchronní worker.
- **Závislosti:** Bez nových crate.

## ADR-064 — Omezené jednorázové sudo pro chmod/chown (E8-T06)

- **Stav:** DONE po společných kontrolách E8-T04 až E8-T07 na Ubuntu
  (2026-12-28).
- **Rozsah:** Funkce 182–183 v uživatelem vybraném minimálním rozsahu.
  Aplikace zjišťuje root stav a nabízí sudo pouze po `PermissionDenied` z
  lokálního chmod/chown. Ostatní zápisy se neeskalují.
- **Bezpečnost:** Přímý backendový pokus proběhne jako první. Uživatel
  potvrzuje přesnou cestu a jednu operaci. Read-only, vzdálený backend a
  proces běžící jako root fallback odmítnou. Po potvrzení TUI uvolní
  terminál; `sudo` dostane pevný program a samostatné argumenty bez shellu.
  Non-UTF8 cesty zůstávají raw `OsString` argumenty.
- **Ověření v kódu:** testy pokrývají potvrzení/zrušení, read-only/root
  odmítnutí, doslovné chmod/chown argumenty, non-UTF8 a metaznaky cesty,
  nenulový exit a chybějící sudo. Testy používají falešné skripty; skutečné
  sudo se nespouští. Společný validační běh T04–T07 prošel na Ubuntu.
- **Závislosti:** Bez nových crate.
