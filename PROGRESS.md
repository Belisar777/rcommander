# PROGRESS.md

## 1. Aktuální etapa a úkol

- **Etapa:** 1 — TUI + konfigurace (**IN_PROGRESS**).
- **Poslední dokončený úkol:** E1-T03 — keymap, profily a detekce konfliktů.
- **Další úkol:** E1-T04 — dva panely, render, barvy z terminálu.
- **Stav etapy:** konfigurační vrstva hotová (E1-T01…T03); TUI, panely, paleta
  a dialog konfigurace zatím neexistují.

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
| E1-T01 | Schéma konfigurace v `rcommander-config` (funkce 147, 148, 156, 157): výchozí hodnoty, strict schéma, validace, `ConfigError` s cestou pole, serializace zpět do TOML. |
| E1-T02 | Načtení konfigurace (funkce 147, 148, 162): XDG rozlišení cesty, `ConfigStore` s `ConfigSource`, chybějící soubor = defaulty, chyby s cestou, reload `Changed`/`Unchanged`/`FileMissing` se zachováním poslední dobré konfigurace; binárka hlásí diagnostiku na stderr bez pádu. |
| E1-T03 | Keymap (funkce 003, 150–154): `KeyChord` s parserem (case-insensitive, mezery, aliasy `Ctrl+M/I/H/[`), `Modifiers`, `Key`, `Action`, `Binding`; profily `default` (odmítá F1–F10) a `mc`; `Keymap` s detekcí konfliktů a přemapováním akce; napojení na `Config::keymap()` a validaci konfigurace. |

Etapa 0: commity `cecb683`, `8d98fe9`. Etapa 1: E1-T01 `5ef511f`,
E1-T02 `4cb51be`.

## 3. Rozpracováno

Nic. E1-T04 dosud nezačatý.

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
| `cargo test --workspace` | OK, **102 testů** prošlo, 0 selhalo |
| `cargo build --release` | OK, `target/release/rcommander` |

Manuální ověření (izolovaný `XDG_CONFIG_HOME` v `/tmp`):

- konflikt `create_file = "Tab"` → `key chord 'Tab' is already bound to switch
  panel` na stderr, binárka dál běží;
- `profile = "mc"` + `create_file = "F5"` → konfigurace se načte;
- `profile = "default"` + `create_file = "F5"` → chyba s odkazem na profil `mc`.

Nálezy opravené v příčině:

- `Display` zkratky vypisoval `Ctrl+p` místo kanonického `Ctrl+P` → sjednocen
  výpis velkých písmen a přidán roundtrip test;
- přemapování akce ponechávalo starou výchozí zkratku aktivní → `bind` nyní
  starou vazbu odstraní (test `rebinding_an_action_replaces_its_previous_chord`);
- `+` jako klávesa má jinou chybu, než test očekával → test ověřuje skutečné
  znění („'+' key“);
- dokumentace rozhodnutí: bloky ADR se několikrát vložily mimo pořadí → pořadí
  ADR-001…ADR-015 programově sjednoceno a ověřeno.

## 5. Známé chyby a blokery

- Žádná chyba bránící E1-T03.
- Prostředí: chybí systémový `rustfmt` a `clippy` bez `sudo`; řešeno lokálními
  balíčky (viz sekce 4). CI tento problém nemá.
- Vědomá omezení:
  - keymapa obsahuje jen povinné minimum akcí (`SPEC.md` §5); další akce
    přibudou s etapami, které je implementují;
  - `mc` profil povoluje F-klávesy, ale zatím nemá vlastní výchozí vazby;
  - `+` nelze použít jako klávesu (oddělovač);
  - `Ctrl+Shift+<písmeno>` se nevyhodnocuje jako nedoručitelné (závisí na
    terminálu, ověření patří do etapy 9);
  - TUI neexistuje, takže keymapu zatím nikdo nepoužívá při běhu.

## 6. Technická rozhodnutí

Viz `docs/decisions.md`: ADR-001…ADR-015. Nová v této etapě:

- ADR-011 — `serde` 1.0 + `toml` 1.2;
- ADR-012 — striktní schéma, neznámé klíče jsou chyba;
- ADR-013 — výchozí hodnoty a meze konfigurace;
- ADR-014 — XDG cesta a bezpečný reload;
- ADR-015 — gramatika zkratek, aliasy terminálu, profily `default`/`mc`,
  přemapování akcí.

## 7. Další konkrétní krok

**E1-T04**: základ TUI (funkce 001, 002, 010, 022):

- přidat `ratatui` + `crossterm` (zapsat ADR s licencemi a MSRV) a první
  terminálovou smyčku s korektním obnovením terminálu při chybě i ukončení;
- vykreslit dva panely s aktivním panelem a stavovým řádkem, barvy z terminálu,
  respektovat `NO_COLOR`;
- použít keymapu z E1-T03 pro Tab/šipky/Esc a připravit vstup pro paletu;
- testy: bez terminálu testovat model panelů a překlad kláves na akce;
  s `ratatui::backend::TestBackend` testovat vykreslení (obsah, aktivní panel);
- spuštění v reálném terminálu ověřit manuálně, ne v CI;
- před commitem fmt, check, clippy `-D warnings`, test a release build.

Navržená zpráva commitu: `feat(config): add key chords, profiles and conflict detection [003,150-154]`
(pro E1-T03), resp. `feat(tui): add two-panel skeleton with terminal colors [001,002,010,022]`.
