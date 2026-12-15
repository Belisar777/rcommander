# PROGRESS.md

## 1. Aktuální etapa a úkol

- **Etapa:** 1 — TUI + konfigurace (**IN_PROGRESS**).
- **Poslední dokončený úkol:** E1-T05 — navigace, myš, skryté soubory
  a spodní stavový řádek.
- **Další úkol:** E1-T06 — řazení, vlastní sloupce a rychlé filtrování.
- **Stav etapy:** konfigurační vrstva a ovladatelný dvoupanelový shell hotové
  (E1-T01…T05); výpis adresářů, příkazová paleta a dialogy zatím neexistují.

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

Etapa 0: commity `cecb683`, `8d98fe9`. Etapa 1: E1-T01 `5ef511f`,
E1-T02 `4cb51be`, E1-T03 `c87ddd8`, E1-T04 `6aa2872`.

## 3. Rozpracováno

Nic. E1-T06 dosud nezačatý.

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
| `cargo test --workspace` | OK, **191 testů** prošlo, 0 selhalo |
| `cargo build --release` | OK, `target/release/rcommander` |

Nové testy E1-T05: `panel` (pohyb, hranice, scroll, značky, skryté položky),
`geometry` (dělení panelů, vnitřní oblast, klikací mapa, scroll offset),
`app` (akce, myš, hranice), `input` (překlad kláves i myši), `ui`
(`TestBackend`: kurzor, značky, skryté položky, stavový řádek) a konfigurační
testy nového pole `keybindings.toggle_hidden`.

Manuální ověření v reálném pty (`pty.fork`, izolovaný `XDG_CONFIG_HOME`,
`stty rows 24 cols 80`, aktuální release binárka):

- `Alt+H` přepnul skryté soubory; stavový řádek zobrazil `hidden shown`;
- `Tab` změnil aktivní panel na `Right`;
- levý klik na pravý panel aktivoval `Right`; kolečko nezměnilo aktivní panel;
- `Esc` ukončil aplikaci s kódem 0;
- alternate screen se zapnul i vypnul právě jednou;
- mouse capture se zapnul i vypnul právě jednou (`1000/1002/1006`);
- stavový řádek zobrazil `Left 0/0`, nápovědu a indikátor skrytých souborů.

Nálezy opravené v příčině:

- výpůjčka `self.show_hidden` současně s `&mut self` → hodnota se načte před
  voláním;
- testovací helper hledal v `String` bajtový offset, ale rámeček `│` je
  vícebajtový → pozice se převádí na počet znaků;
- manuální test nejprve běžel se starou release binárkou a neplatnou
  konfigurací → nezbytný `cargo build --release` před pty ověřením;
- `Alt+H` se v terminálu může rozdělit na `Esc` a `h`; ověřeno, že crossterm
  při společném příchodu bajtů doručí `Alt+H`.

## 5. Známé chyby a blokery

- Žádná chyba bránící E1-T05.
- Prostředí: chybí systémový `rustfmt` a `clippy` bez `sudo`; řešeno lokálními
  balíčky (viz sekce 4). CI tento problém nemá.
- Vědomá omezení:
  - panely zatím neobsahují výpis adresáře (etapa 2), jen placeholder;
  - `Enter` a `Backspace` jen oznámí, že navigace adresářů přijde s backendem;
  - spodní řádek je stavový/ příkazový pruh bez zadávání příkazů; vlastní
    příkazový řádek je funkce 165 (etapa 8);
  - příkazová paleta (Ctrl+P) je v keymapě, ale akce zatím nemá UI (E1-T08);
  - kontextová nabídka myší (020) a ostatní tlačítka jsou E1-T08;
  - `Esc` ukončuje aplikaci, protože dialogy zatím neexistují; až vzniknou,
    budou `Cancel` spotřebovávat;
  - kurzor je index do viditelných položek; po skutečném výpisu adresáře
    (etapa 2) se bude stav po reloadu zarovnávat podle jména;
  - `ratatui` 0.29 místo 0.30 kvůli MSRV 1.85 (ADR-016).

## 6. Technická rozhodnutí

Viz `docs/decisions.md`: ADR-001…ADR-017. Nová v této etapě:

- ADR-011 — `serde` 1.0 + `toml` 1.2;
- ADR-012 — striktní schéma, neznámé klíče jsou chyba;
- ADR-013 — výchozí hodnoty a meze konfigurace;
- ADR-014 — XDG cesta a bezpečný reload;
- ADR-015 — gramatika zkratek, aliasy terminálu, profily `default`/`mc`;
- ADR-016 — `ratatui` 0.29, životní cyklus terminálu, jen ANSI barvy,
  `NO_COLOR`, start jen při terminálovém stdout, dočasné ukončení na `Esc`;
- ADR-017 — čistý view model panelu, definice skrytého souboru, `Alt+H`,
  značky podle jména, společná geometrie render/hit-test, myš a rozsah
  spodního řádku (005 bez zadávání příkazů, to je 165).

## 7. Další konkrétní krok

**E1-T06**: řazení, vlastní sloupce a rychlé filtrování (funkce 007, 008, 009):

- doplnit model panelu o zdrojová metadata potřebná pro řazení
  (název/velikost/datum/přípona) a stabilní řazení;
- zobrazit volitelné sloupce a jejich šířky bez rozbití Unicode šířky;
- rychlé filtrování jako filtr viditelných položek, ne destruktivní změna dat;
- respektovat `NO_COLOR`, terminálové barvy a malé terminály;
- testy: každý klíč řazení, stabilita při shodě, prázdný filtr, Unicode názvy,
  hranice sloupců a vykreslení přes `TestBackend`;
- bez souborového I/O (skutečná metadata dodá `fs-local` v etapě 2);
- před commitem fmt, check, clippy `-D warnings`, test a release build.

Navržená zpráva commitu pro E1-T05:
`feat(tui): add navigation, mouse and status line [002,004,005,006]`.
