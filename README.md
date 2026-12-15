# rcommander

Moderní dvoupanelový správce souborů pro Linux v Rustu, inspirovaný Midnight
Commanderem. Zdroj pravdy pro rozsah funkcí je [`SPEC.md`](SPEC.md), pravidla
vývoje popisuje [`AGENTS.md`](AGENTS.md).

## Stav: etapa 1 rozpracovaná — konfigurace + TUI shell

Etapa 0 (kostra workspace) je hotová a commitnutá. V etapě 1 existuje
**konfigurační vrstva** a **základ TUI**:

- schéma TOML, výchozí hodnoty, validace, načtení
  z `${XDG_CONFIG_HOME:-~/.config}/rcommander/config.toml`, bezpečný reload;
- klávesové zkratky s profily `default`/`mc` a detekcí konfliktů;
- dvoupanelový terminálový shell (funkce 001, 002, 010, 022): ohraničené
  panely s aktivním panelem, `Tab` přepíná panely, `Esc` ukončí aplikaci,
  `Ctrl+C` ukončí vždy; barvy se berou z terminálu a `NO_COLOR` je respektován.

Co zatím **není** implementované: výpis adresářů, navigace v souborech,
příkazová paleta, dialogy a jakékoli souborové operace. Panely proto zatím
zobrazují poctivý placeholder. Při piping výstupu se TUI vůbec nespustí a
binárka vypíše oznámení bez escape sekvencí.

Co v projektu existuje:

- Rust workspace s vrstvami podle `SPEC.md` (jádro, backendy, archivy,
  přejmenování, hledání, konfigurace, TUI, aplikace);
- typované chyby v `rcommander-core` (`thiserror`) s testy;
- konfigurace v `rcommander-config` (funkce 147, 148, 150–154, 156, 157, 162)
  s testy, včetně keymapy a detekce konfliktů;
- TUI v `rcommander-tui` (funkce 001, 002, 010, 022) s testy vykreslení přes
  `TestBackend` a korektním obnovením terminálu;
- minimální CLI s logováním do stderr přes `tracing` (`RUST_LOG`);
- testovací fixtures v `tests/fixtures/` a integrační testy binárky;
- dokumentace: `docs/architecture.md`, `docs/decisions.md`, `TASKS.md`,
  `PROGRESS.md`, `config.example.toml`;
- CI workflow (fmt, check, clippy, test, release build).

## Požadavky

- Linux (primárně Ubuntu), terminál;
- Rust 1.85 nebo novější (edition 2024).

## Sestavení a spuštění

```bash
cargo build --release
./target/release/rcommander --version
./target/release/rcommander --help
./target/release/rcommander          # v terminálu otevře dva panely
```

Interaktivní režim vyžaduje terminál. Pokud je výstup přesměrovaný nebo
piped, binárka místo TUI vypíše oznámení a skončí s kódem 0, aby se nerozbily
skripty.

## Testy

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release
```

Všechny testy v etapách 0–1 běží offline a nepoužívají skutečné uživatelské
adresáře; mutující testy pracují v `tempfile` adresáři. Vykreslení TUI se
testuje přes `ratatui::backend::TestBackend`, bez skutečného terminálu.

## Konfigurace

Cílové umístění je `${XDG_CONFIG_HOME:-~/.config}/rcommander/config.toml`.
Komentovaný příklad je [`config.example.toml`](config.example.toml).

Schéma je implementované v `crates/config` (etapa 1, úkol E1-T01) včetně
výchozích hodnot a validace: neznámé klíče jsou odmítnuty s názvem pole a
neplatné hodnoty vypíšou povolené varianty. Načtení souboru z XDG cesty a
reload za běhu přijdou v E1-T02, takže binárka tento soubor zatím nečte.

## Dokumentace

- [`SPEC.md`](SPEC.md) — schválený rozsah funkcí a etap;
- [`docs/architecture.md`](docs/architecture.md) — vrstvy a rozhraní;
- [`docs/decisions.md`](docs/decisions.md) — technická rozhodnutí;
- [`TASKS.md`](TASKS.md) — etapy, úkoly a stav;
- [`PROGRESS.md`](PROGRESS.md) — aktuální stav a výsledky testů.

## Mimo rozsah

Projekt záměrně neobsahuje interní editor ani prohlížeč, PDF/obrázkové náhledy,
strom adresářů, více záložek, koš, DEB balíček, vlastní barevná témata ani Nerd
Fonts ikony. Podrobný seznam je v `SPEC.md` (položky označené **N**).
