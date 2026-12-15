# PROGRESS.md

## 1. Aktuální etapa a úkol

- **Etapa:** 0 — Kostra (**DONE**, čeká na schválení pokračování).
- **Poslední dokončený úkol:** E0-T06 (CI) a ověřovací brána E0.
- **Etapa 1 zatím nezačata** — podle `AGENTS.md` §11/§12 vyžaduje schválení.

## 2. Dokončeno

| Úkol | Výstup |
|---|---|
| E0-T01 | Workspace `Cargo.toml` s resolverem 3, edition 2024, MSRV 1.85 a devíti crates: `core`, `fs-local`, `fs-remote`, `archive`, `rename`, `search`, `config`, `tui`, `app`. |
| E0-T02 | `rcommander-core`: `CoreError` (I/O s cestou a `source()`, `Unsupported`, `Config`, `Refused`), alias `Result<T>`, 4 unit testy. |
| E0-T03 | Binárka `rcommander`: `--help`, `--version`, poctivé oznámení skeletonu, exit 2 pro neznámý argument, ne-UTF8 argument bez paniky; logování `tracing` do stderr s `RUST_LOG`; 8 unit + 4 integrační testy. |
| E0-T04 | `.gitignore`, `README.md`, `config.example.toml`, `TASKS.md`, `PROGRESS.md`, `docs/architecture.md`, `docs/decisions.md` (ADR-001…ADR-010). |
| E0-T05 | `tests/fixtures/sample.txt` + `README.md` s pravidly; 4 testy ověřující existenci, obsah, kopii do `tempfile` a chybový stav chybějící fixture. |
| E0-T06 | `.github/workflows/ci.yml`: fmt, check, clippy `-D warnings`, test, release build. |

Bez implementovaných uživatelských funkcí: žádná z položek 001–202 není
označena jako hotová. Crate `fs-local`, `fs-remote`, `archive`, `rename`,
`search`, `config`, `tui` obsahují jen dokumentaci svého budoucího rozsahu.

Počáteční commit: `cecb683` — `chore(workspace): add stage 0 skeleton`.

## 3. Rozpracováno

Nic. Práce je ukončena na hranici etapy 0.

## 4. Výsledky posledních testů

Prostředí: Ubuntu 26.04, `rustc 1.93.1`, `cargo 1.93.1`. Systém nemá
nainstalovaný `rustfmt` ani `clippy` a není dostupné `sudo`; oba nástroje byly
spuštěny z balíčků Ubuntu 1.93 (`rustfmt 1.8.0`, `clippy 0.1.93`) rozbalených
do `/tmp/opencode/rust-tools` a přidaných do `PATH`. CI používá standardní
toolchain s komponentami `rustfmt` a `clippy`.

| Příkaz | Výsledek |
|---|---|
| `cargo fmt --all -- --check` | OK (bez změn) |
| `cargo check --workspace --all-targets` | OK |
| `cargo clippy --workspace --all-targets -- -D warnings` | OK, 0 varování |
| `cargo test --workspace` | OK, 20 testů prošlo (core 4+4, app 8+4), 0 selhalo |
| `cargo build --release` | OK, `target/release/rcommander` |

Manuální ověření binárky:

- `rcommander --version` → `rcommander 0.1.0`, exit 0;
- `rcommander` → oznámení „stage 0 skeleton … not implemented yet“, exit 0;
- `rcommander --bogus` → chyba na stderr, exit 2.

Cestou opravené nálezy (ne obcházení testů):

- `clippy::never_loop` v `cli::parse` → parser přepsán na explicitní zpracování
  jednoho argumentu s odmítnutím dalších;
- `dead_code` u `CliError::argument` → nepotřebný accessor odstraněn, test
  ověřuje `Display`.

## 5. Známé chyby a blokery

- Žádná chyba bránící etapě 0.
- Prostředí: chybí systémový `rustfmt` a `clippy` bez `sudo`; řešeno lokálními
  balíčky (viz sekce 4). CI tento problém nemá.

## 6. Technická rozhodnutí

Viz `docs/decisions.md`: ADR-001 workspace a názvy, ADR-002 edition/MSRV,
ADR-003 minimální závislosti, ADR-004 vlastní CLI parser, ADR-005 logování,
ADR-006 jazyk kódu a dokumentace, ADR-007 lint politika, ADR-008 chování
skeleton binárky, ADR-009 fixtures a izolace, ADR-010 ne-UTF8 cesty.

Použité závislosti: `thiserror` (core), `tracing` + `tracing-subscriber`
(app), `tempfile` (dev). Nic dalšího.

## 7. Další konkrétní krok

Po schválení pokračování začít etapou 1 úkolem **E1-T01**: návrh schématu TOML,
výchozí hodnoty a validace pro funkce 147, 148, 156–158, s testy chybných voleb.
Předtím znovu ověřit `cargo fmt`/`clippy`/`test` a připravit commit
`chore(workspace): add stage 0 skeleton`.
