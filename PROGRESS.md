# PROGRESS.md

## 1. Aktuální etapa a úkol

- **Etapa:** 1 — TUI + konfigurace (**IN_PROGRESS**).
- **Poslední dokončený úkol:** E1-T04 — dvoupanelový TUI shell, barvy
  z terminálu.
- **Další úkol:** E1-T05 — navigace, myš a stavový a příkazový řádek.
- **Stav etapy:** konfigurační vrstva a základ TUI hotové (E1-T01…T04); výpis
  adresářů, navigace, paleta a dialog konfigurace zatím neexistují.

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

Etapa 0: commity `cecb683`, `8d98fe9`. Etapa 1: E1-T01 `5ef511f`,
E1-T02 `4cb51be`, E1-T03 `c87ddd8`.

## 3. Rozpracováno

Nic. E1-T05 dosud nezačatý.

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
| `cargo test --workspace` | OK, **144 testů** prošlo, 0 selhalo |
| `cargo build --release` | OK, `target/release/rcommander` |

Rozložení nových testů: `rcommander-tui` 42 jednotkových testů (theme, panel,
app, input, ui, lib); `rcommander-app` end-to-end test navíc ověřuje, že piping
neobsahuje escape sekvence.

Manuální ověření v reálném pty (`script`, izolovaný `XDG_CONFIG_HOME`,
`stty rows 24 cols 80`):

- vykresleny oba panely s titulky `Left`/`Right` a poctivým placeholderem;
- `Tab` proběhl, aplikace reagovala;
- `Esc` ukončil aplikaci s kódem 0;
- alternate screen se zapnul i vypnul právě jednou (terminál obnoven);
- s `NO_COLOR=1` zmizely barevné SGR sekvence (`38;5;6`), tučný řádek
  aktivního panelu zůstal.

Nálezy opravené v příčině:

- let-chains (`if let ... && let ...`) nejsou v MSRV 1.85 dostupné → nahrazeny
  vnořenými `if let`, aby projekt zůstal kompatibilní s ADR-002;
- `ratatui` 0.30.2 vyžaduje Rust 1.88, což je nad workspace MSRV → zvolen
  `ratatui` 0.29 (MSRV 1.74), rozhodnutí a plán upgradu zapsán v ADR-016;
- původní oznámení tvrdilo, že neexistuje konfigurace → text rozlišen na
  neterminálové oznámení s aktuálním stavem.

## 5. Známé chyby a blokery

- Žádná chyba bránící E1-T04.
- Prostředí: chybí systémový `rustfmt` a `clippy` bez `sudo`; řešeno lokálními
  balíčky (viz sekce 4). CI tento problém nemá.
- Vědomá omezení:
  - panely zatím neobsahují výpis adresáře (etapa 2), jen placeholder;
  - navigace, označování, myš a příkazový/ stavový řádek jsou E1-T05;
  - příkazová paleta (Ctrl+P) je v keymapě, ale akce zatím nemá UI (E1-T08);
  - `Esc` ukončuje aplikaci, protože dialogy neexistují; až vzniknou, budou
    `Cancel` spotřebovávat;
  - `ratatui` 0.29 místo 0.30 kvůli MSRV 1.85 (ADR-016); upgrade je vázán na
    případnou změnu ADR-002;
  - interaktivní cesta se automaticky netestuje v pty (jen unit testy
    vykreslení a ruční ověření), protože přidání pty závislosti by bylo
    nad rámec etapy.

## 6. Technická rozhodnutí

Viz `docs/decisions.md`: ADR-001…ADR-016. Nová v této etapě:

- ADR-011 — `serde` 1.0 + `toml` 1.2;
- ADR-012 — striktní schéma, neznámé klíče jsou chyba;
- ADR-013 — výchozí hodnoty a meze konfigurace;
- ADR-014 — XDG cesta a bezpečný reload;
- ADR-015 — gramatika zkratek, aliasy terminálu, profily `default`/`mc`;
- ADR-016 — `ratatui` 0.29, životní cyklus terminálu, jen ANSI barvy,
  `NO_COLOR`, start jen při terminálovém stdout, dočasné ukončení na `Esc`.

## 7. Další konkrétní krok

**E1-T05**: navigace a stavový/ příkazový řádek (funkce 002, 004, 005, 006):

- doplnit stav panelu: kurzor, výběr, hidden files přepínač, stavový řádek;
- napojit šipky/PageUp/PageDown/Home/End/Enter/Backspace/Space na akce
  z keymapy (akce už v `Action` existují, chybí chování a testy);
- myš: klik na panel/ položku, kontextová nabídka až v E1-T08;
- připravit spodní příkazový řádek jako budoucí vstup pro paletu;
- testy: pohyb kurzoru, hranice seznamu, označování, přepnutí panelu,
  překlad kláves a vykreslení kurzoru přes `TestBackend`;
- bez blokování UI; reálný terminál ověřit manuálně;
- před commitem fmt, check, clippy `-D warnings`, test a release build.

Navržená zpráva commitu: `feat(tui): add two-panel shell with terminal colors [001,002,010,022]`
(pro E1-T04), resp. `feat(tui): add navigation and status line [002,004,005,006]`.
