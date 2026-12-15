# PROGRESS.md

## 1. Aktuální etapa a úkol

- **Etapa:** 1 — TUI + konfigurace (**IN_PROGRESS**).
- **Poslední dokončený úkol:** E1-T01 — schéma TOML, výchozí hodnoty a validace.
- **Další úkol:** E1-T02 — načtení konfigurace z XDG cesty, diagnostika a reload.
- **Stav etapy:** rozpracovaná; TUI, keymap a paleta zatím neexistují.

## 2. Dokončeno

### Etapa 0 — Kostra

| Úkol | Výstup |
|---|---|
| E0-T01 | Workspace s devíti crates odpovídajícími `SPEC.md` §4. |
| E0-T02 | `CoreError` s kontextem cesty a `source()`, alias `Result<T>`. |
| E0-T03 | Binárka `rcommander`: `--help`, `--version`, poctivé oznámení skeletonu, exit 2 pro neznámý argument, logování `tracing`. |
| E0-T04 | `.gitignore`, `README.md`, `config.example.toml`, `TASKS.md`, `PROGRESS.md`, `docs/architecture.md`, `docs/decisions.md`. |
| E0-T05 | Fixtures `tests/fixtures/` s dokumentací, testy izolace přes `tempfile`. |
| E0-T06 | CI workflow: fmt, check, clippy `-D warnings`, test, release build. |

### Etapa 1 — TUI + konfigurace

| Úkol | Výstup |
|---|---|
| E1-T01 | Schéma konfigurace v `rcommander-config` (funkce 147, 148, 156, 157): `Config`, `General`, `Panels` (`Layout`, `SortKey`), `Keybindings` (`KeyProfile`), `External`, `Transfers`; výchozí hodnoty, strict schéma (`deny_unknown_fields`), validace (`concurrency` 1–16, editor s `{path}` a bez NUL, neprázdné zkratky bez řídicích znaků), `ConfigError` s poli a srozumitelnými zprávami, serializace zpět do TOML. Testy: 23 (20 unit + 3 integrační nad `config.example.toml`). |

Etapa 0: počáteční commit `cecb683`, evidence v `8d98fe9`.

## 3. Rozpracováno

Nic. E1-T02 dosud nezačatý (čeká na pokyn k pokračování v rámci etapy 1).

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
| `cargo test --workspace` | OK, **43 testů** prošlo, 0 selhalo |
| `cargo test -p rcommander-config` | OK, 20 unit + 3 integrační |
| `cargo build --release` | OK, `target/release/rcommander` |

Nálezy opravené v příčině (ne obcházením testů):

- `clippy::derivable_impls` u `Config::default` → použito `derive(Default)`;
- chybová zpráva u `transfers.concurrency` neuváděla skutečnou hodnotu →
  doplněno „(got N)“ a test ověřuje konkrétní číslo;
- chybně vložený blok ADR-010 do pořadí rozhodnutí → přesunut zpět před ADR-011.

## 5. Známé chyby a blokery

- Žádná chyba bránící E1-T01.
- Prostředí: chybí systémový `rustfmt` a `clippy` bez `sudo`; řešeno lokálními
  balíčky (viz sekce 4). CI tento problém nemá.
- Vědomá omezení etapy 1: konfigurace se zatím nenačítá ze souboru (E1-T02),
  klávesové zkratky se jen hrubě validují (E1-T03), TUI neexistuje (E1-T04…).
- `config.example.toml` deklaruje záměr, ne aktuální chování: binárka jej
  zatím nečte.

## 6. Technická rozhodnutí

Viz `docs/decisions.md`: ADR-001…ADR-013. Nová v této etapě:

- ADR-011 — `serde` 1.0 + `toml` 1.2 (licence MIT OR Apache-2.0, MSRV 1.85);
- ADR-012 — striktní schéma, neznámé klíče jsou chyba;
- ADR-013 — výchozí hodnoty a meze (`concurrency` 1–16, editor s `{path}`,
  skryté soubory vypnuté, mazání s potvrzením).

## 7. Další konkrétní krok

**E1-T02**: načtení konfigurace z `${XDG_CONFIG_HOME:-~/.config}/rcommander/config.toml`:

- chybějící soubor = výchozí hodnoty bez chyby (a jasné oznámení v logu);
- nečitelný soubor nebo neplatný TOML = srozumitelná chyba s cestou, žádný pád;
- reload za běhu (funkce 162) s testy, že neplatná změna nechá běžet původní
  konfiguraci;
- testy s `tempfile` a izolovaným `XDG_CONFIG_HOME`, žádný skutečný domovský
  adresář;
- před commitem znovu fmt, check, clippy `-D warnings`, test a release build.

Navržená zpráva commitu: `feat(config): add TOML schema, defaults and validation [147,148,156,157,158]`.
