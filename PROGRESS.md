# PROGRESS.md

## 1. Aktuální etapa a úkol

- **Etapa:** 1 — TUI + konfigurace (**IN_PROGRESS**).
- **Poslední dokončený úkol:** E1-T08 — příkazová paleta s fuzzy hledáním
  a kontextová nabídka myší.
- **Další úkol:** E1-T09 — TUI dialog konfigurace (čeká na schválení
  pokračování).
- **Stav etapy:** konfigurační vrstva a ovladatelný dvoupanelový shell s paletou
  a kontextovou nabídkou hotové (E1-T01…T08); výpis adresářů, konfigurační
  dialog a dialogy souborových operací zatím neexistují.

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

Etapa 0: commity `cecb683`, `8d98fe9`. Etapa 1: E1-T01 `5ef511f`,
E1-T02 `4cb51be`, E1-T03 `c87ddd8`, E1-T04 `6aa2872`,
E1-T05 `d00f801`, E1-T06 `5c677bc`, E1-T07 `18816c9`.

## 3. Rozpracováno

Nic. E1-T08 je dokončený a čeká na commit a schválení pokračování
E1-T09.

## 4. Výsledky posledních testů

Prostředí: Ubuntu 26.04, `rustc 1.93.1`, `cargo 1.93.1`. Systém nemá
nainstalovaný `rustfmt` ani `clippy` a není dostupné `sudo`; oba nástroje se
spouštějí z balíčků Ubuntu 1.93 rozbalených do `/tmp/opencode/rust-tools`
(`rustfmt 1.8.0`, `clippy 0.1.93`) přidaných do `PATH`. CI používá standardní
toolchain s komponentami `rustfmt` a `clippy`.

| Příkaz | Výsledek |
|---|---|
| `cargo fmt --all -- --check` | OK |
| `cargo check --workspace --all-targets` | OK |
| `cargo clippy --workspace --all-targets -- -D warnings` | OK, 0 varování |
| `cargo test --workspace` | OK, **288 testů** prošlo, 0 selhalo |
| `cargo build --release` | OK, `target/release/rcommander` |

Nové testy E1-T08: `crates/config/src/keymap.rs` (`chord_for`),
`tui::palette` (seznam akcí a zkratek, fuzzy shody a skóre, reset výběru,
prázdný výsledek, kontextové položky, navigace `ContextMenu`), `tui::input`
(překlad paletových kláves, pravé tlačítko myši), `tui::geometry`
(`context_menu_area` a clamping k okrajům), `tui::app` (otevření/spuštění/
zrušení palety, backspace a navigace, prázdný výsledek, modální pohlcení akcí,
pravé tlačítko nad položkou/prázdným panelem/statusem, spuštění nabídky,
zavření levým klikem, pohlcení myši během palety) a `tui::ui` (`TestBackend`:
paleta s dotazem a zkratkami, prázdný výsledek a zavření, nabídka u ukazatele
i okraje, malý terminál).

Manuální ověření v reálném pty (`pty.fork`, izolovaný `XDG_CONFIG_HOME`,
`TIOCSWINSZ` 24×80, aktuální release binárka):

- `Ctrl+P` otevřel `Command palette (Enter run, Esc close)` se seznamem akcí
  a zkratkou `Alt+S` u `cycle sort`;
- zadání `sort` zobrazilo `> sort_` a `Enter` paletu zavřel a provedl
  `cycle sort` (`sort name` → `sort size`);
- dotaz `zzzz` zobrazil `No matching commands.` a `Esc` paletu zavřel bez
  ukončení aplikace;
- pravé tlačítko myši (SGR `\x1b[<2;10;5M`) otevřelo kontextovou nabídku
  `Actions` nad prázdným panelem s `quick filter` a `toggle hidden files`;
  `Down` + `Enter` provedl `cycle sort` (`sort size` → `sort date`);
- druhé otevření nabídky a `Esc` ji zavřelo bez ukončení aplikace;
- závěrečný `Esc` ukončil aplikaci s kódem 0;
- alternate screen se zapnul i vypnul právě jednou;
- mouse capture se zapnul i vypnul právě jednou (`1000/1002/1006`).

Nálezy opravené v příčině:

- při zavádění pravé tlačítko myši odhalilo neúplný `match PointerKind`
  v `App::handle_pointer`; doplněna explicitní větev s komentářem, že pravé
  kliknutí je odbaveno před `match`em;
- jeden nový test kontextové nabídky nejprve klikal na pravý (prázdný) panel,
  kde správně není položka `open`; test byl opraven na levý panel s položkami.

## 5. Známé chyby a blokery

- Žádná chyba bránící E1-T08.
- Prostředí: chybí systémový `rustfmt` a `clippy` bez `sudo`; řešeno lokálními
  balíčky (viz sekce 4). CI tento problém nemá.
- Vědomá omezení:
  - panely zatím neobsahují výpis adresáře (etapa 2), jen placeholder;
    metadata pro sloupce, řazení i informace o souboru jsou proto zatím jen
    volitelné hodnoty view modelu bez skutečného naplnění;
  - oblíbené adresáře se načítají jen z konfigurace, interaktivní přidání či
    odebrání zatím neexistuje; cesta v TOML musí být absolutní a UTF-8;
  - historie adresářů je v paměti a neukládá se mezi běhy;
  - po výběru oblíbeného adresáře panel zůstane prázdný s placeholderem,
    protože skutečný výpis adresáře je etapa 2;
  - příkazová paleta nabízí jen akce vázané v keymapě; neimplementované akce
    (`open`, `parent directory`, `create file`) po výběru zobrazí poctivé
    oznámení;
  - kontextová nabídka je jen na pravé tlačítko myši (bez klávesové zkratky,
    protože výchozí profil nesmí vyžadovat F-klávesy) a funguje jen
    v terminálech, které dodávají události myši;
  - v paletě se `Ctrl+P` a další zkratky nepropagují, `Esc` paletu zavře;
  - spodní řádek je stavový/ příkazový pruh bez zadávání příkazů; vlastní
    příkazový řádek je funkce 165 (etapa 8);
  - v modálních overlayích a kontextové nabídce `Esc` zavírá overlay/nabídku;
    mimo ně a režim filtru ukončuje aplikaci, protože dialogy ještě neexistují;
  - řazení a filtr jsou stav panelu v paměti, neukládají se do konfigurace;
  - datum se zobrazuje v UTC (`YYYY-MM-DD HH:MM`), protože lokální zóna by
    vyžadovala novou závislost;
  - `ratatui` 0.29 místo 0.30 kvůli MSRV 1.85 (ADR-016);
  - režim úprav filtru pohlcuje klávesy, takže `Tab` a další akce fungují až
    po jeho ukončení (kromě `Ctrl+C`).

## 6. Technická rozhodnutí

Viz `docs/decisions.md`: ADR-001…ADR-020. Nová v této etapě:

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
  akcí a myši.

## 7. Další konkrétní krok

**E1-T09** (po schválení): TUI dialog konfigurace (funkce 164):

- navrhnout čistý view model konfiguračního dialogu nad `Config` a `Keymap`
  bez souborového I/O a bez zápisu tajných údajů;
- umožnit zobrazení a editaci základních voleb (skryté soubory, sloupce,
  oblíbené adresáře, klávesové zkratky) s validací a poctivým oznámením;
- vykreslení a ovládání dialogu přes `TestBackend` včetně malého terminálu,
  kolizí kláves a zrušení bez ztráty dat;
- před commitem fmt, check, clippy `-D warnings`, test a release build.

Navržená zpráva commitu pro E1-T08:
`feat(tui): add command palette and mouse context menu [003,020]`.
