# PROGRESS.md

## 1. Aktuální etapa a úkol

- **Etapa:** 1 — TUI + konfigurace (**IN_PROGRESS**).
- **Poslední dokončený úkol:** E1-T02 — načtení konfigurace, diagnostika a reload.
- **Další úkol:** E1-T03 — keymap, profily a detekce konfliktů.
- **Stav etapy:** konfigurační vrstva hotová (E1-T01, E1-T02); TUI, panely,
  paleta a keymap zatím neexistují.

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
| E1-T01 | Schéma konfigurace v `rcommander-config` (funkce 147, 148, 156, 157): výchozí hodnoty, strict schéma, validace (`concurrency` 1–16, editor s `{path}` a bez NUL, neprázdné zkratky), `ConfigError` s cestou pole, serializace zpět do TOML. |
| E1-T02 | Načtení konfigurace (funkce 147, 148, 162): čisté XDG rozlišení cesty, `ConfigStore` s `ConfigSource`, chybějící soubor = defaulty, chyby s cestou (`ConfigLoadError`), reload s `Changed`/`Unchanged`/`FileMissing`, zachování poslední dobré konfigurace při chybě; binárka načte konfiguraci při startu a diagnostiku vypíše na stderr bez pádu. Testy: 15 v `load.rs`/`load_config.rs` + 3 end-to-end v `crates/app/tests/config_diagnostics.rs`. |

Etapa 0: commity `cecb683` a `8d98fe9`. Etapa 1: E1-T01 commit `5ef511f`.

## 3. Rozpracováno

Nic. E1-T03 dosud nezačatý.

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
| `cargo test --workspace` | OK, **67 testů** prošlo, 0 selhalo |
| `cargo build --release` | OK, `target/release/rcommander` |

Manuální ověření (izolovaný `XDG_CONFIG_HOME` v `/tmp`): neplatná konfigurace
(`concurrency = 0`) vypsala na stderr pole `transfers.concurrency` a binárka
dál běžela; platná konfigurace vypsala „configuration loaded“.

Nálezy opravené v příčině:

- text skeletonu po napojení konfigurace tvrdil „configuration loading … not
  implemented yet“ → upraven na „stage 1 work in progress“ s výčtem skutečně
  chybějících částí a testy ověřují poctivost oznámení;
- chybně vložený blok ADR do pořadí rozhodnutí → přesunut na konec (ADR-014).

## 5. Známé chyby a blokery

- Žádná chyba bránící E1-T02.
- Prostředí: chybí systémový `rustfmt` a `clippy` bez `sudo`; řešeno lokálními
  balíčky (viz sekce 4). CI tento problém nemá.
- Vědomá omezení: konfiguraci zatím nikdo nepoužívá pro chování aplikace (TUI
  neexistuje), reload není automaticky sledován (volá se explicitně), klávesové
  zkratky se jen hrubě validují (E1-T03).
- `config.example.toml` odpovídá schématu a je testován, ale binárka jej
  nečte z repozitáře — čte pouze uživatelskou XDG cestu.

## 6. Technická rozhodnutí

Viz `docs/decisions.md`: ADR-001…ADR-014. Nová v této etapě:

- ADR-011 — `serde` 1.0 + `toml` 1.2 (MIT OR Apache-2.0, MSRV 1.85);
- ADR-012 — striktní schéma, neznámé klíče jsou chyba;
- ADR-013 — výchozí hodnoty a meze konfigurace;
- ADR-014 — XDG cesta, chybějící soubor = defaulty, reload zachovává poslední
  dobrou konfiguraci (i při zmizení souboru).

## 7. Další konkrétní krok

**E1-T03**: keymap a profily (funkce 003, 150–154):

- datový typ klávesové zkratky (modifikátory + klávesa) s parserem a testy;
- profily `default` (bez F1–F10) a volitelný `mc` s F-klávesami;
- detekce konfliktů s čitelnou chybou a návrhem alternativy;
- napojení na validaci konfigurace z E1-T01 (nahradit hrubou kontrolu zkratek);
- testy: platné/neplatné zkratky, kolize, ne-UTF8/nečitelný vstup, profil `mc`;
- před commitem fmt, check, clippy `-D warnings`, test a release build.

Navržená zpráva commitu: `feat(config): load TOML from XDG path with safe reload [147,148,162]`
(pro E1-T02), resp. `feat(config): add keymap profiles and conflict detection [003,150-154]`.
