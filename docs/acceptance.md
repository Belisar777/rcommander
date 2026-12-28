# Akceptační scénáře

Záznam ověření podle `SPEC.md` §7. Automatický test ani test přes PTY se
nevydává za ruční průchod v GNOME Terminalu. Neprovedené části jsou uvedené
otevřeně.

## Prostředí

- Ubuntu 26.04.1 LTS, x86_64, Linux 7.0.0-48-generic.
- Intel Core Ultra 7 155H, 31.8 GiB RAM.
- Binárka `target/release/rcommander`, PTY 80×24 poskytnutý běhovým
  prostředím; ne GNOME Terminal ani tmux.
- `gio`, SSH klient, `7z` a `unrar` jsou dostupné. `gnome-terminal`, `tmux`,
  `sshd`, `smbd` a `smbclient` dostupné nejsou. Proměnné `DISPLAY`,
  `WAYLAND_DISPLAY` a `SSH_AUTH_SOCK` jsou nastavené.
- Domovský konfigurační adresář je v tomto běhu read-only. Aplikace se
  spustila, ale při ukončení oznámila, že nemůže uložit poslední pracovní
  relaci.

## Výsledky

| # | Skutečný výsledek | Důkaz a otevřená část |
| --- | --- | --- |
| 1 | **Částečně ověřeno přes PTY.** Release binárka zobrazila levý i pravý panel. `Ctrl+P` otevřelo paletu, `Esc` ji zavřelo a `Tab` přesunul zvýraznění na pravý panel. | GNOME Terminal a tmux nebyly dostupné. Uložení relace při ukončení skončilo očekávaným varováním kvůli read-only `~/.config`; běžné uložení relace takto ručně ověřeno není. |
| 2 | **Automatické testy prošly; ruční operace neprovedeny.** Lokální testy pokrývají vytvoření, kopii, přesun, přejmenování, kolize, mazání a odmítnutí oprávnění. | `crates/fs-local/src/backend.rs` testuje operace v dočasných adresářích. Ruční vytvoření `novy.txt` ani odmítnutí oprávnění v TUI zde neproběhlo. |
| 3 | **Automatické testy prošly; systémové MIME aplikace neověřeny.** Fake launcher ověřuje volání `gio open` jako program s argumenty; testy pokrývají odmítnutí automatického spuštění executable. Vstup do archivu je pokryt TestBackend testy. | Skutečné otevření PDF/JPG přes desktopové asociace nebylo provedeno. |
| 4 | **Automatické testy prošly; ruční TUI průchod neproveden.** `scenario_four_preview_matches_rules` ověřuje výsledek pravidel včetně odstranění diakritiky, změny mezer a prefixu. Další testy pokrývají náhled, kolize, výměnu A ↔ B a Undo. | `crates/rename/src/plan.rs` a `crates/rename/src/execute.rs`. |
| 5 | **Automatické testy prošly; ruční TUI průchod neproveden.** Testy používají fixture ZIP/TAR/TAR.GZ/TAR.XZ/7z/RAR, pokrývají vybrané položky a odmítají traversal mimo cíl. | `crates/archive/tests/{read_archives,extract_archives}.rs`; `7z` a `unrar` jsou v prostředí dostupné. |
| 6 | **Offline části prošly; live servery nebyly dostupné.** FTP/FTPS se testuje loopback serverem, SFTP validací a fake backendem a SMB fake seamem; testy přenosů pokrývají zachování cíle při selhání či zrušení. | Není dostupné `sshd` ani `smbd`/`smbclient`, proto zde nebylo možné provést přihlášení klíčem/agentem ani SMB. Žádné skutečné vzdálené servery nebyly použity. Podrobnosti jsou v `docs/security.md`. |
| 7 | **Automaticky integračně ověřeno; ruční keypress průchod neproveden.** TUI nabízí `Reload configuration` v paletě a výchozí `Alt+Shift+U`. Testy ověřují načtení upravené keymapy bez restartu a zachování poslední platné konfigurace po neplatném TOML. | `crates/tui/src/lib.rs::configuration_reload_tests`; potvrzeno v Ubuntu `log-cargo.txt` (commit `dcea801`). Běžící aplikace soubor sama nesleduje; uživatel reload vyvolá explicitně. |
| 8 | **Ověřeno benchmarkem.** Zátěž 10 000 položek prošla; během kopie a výpočtu velikosti proběhlo 234 render průchodů. | Příkaz `cargo bench -p rcommander-tui --bench responsiveness`; přesné časy a RSS jsou v `docs/performance.md`. |
| 9 | **Automatický akceptační test prošel; ruční průchod neproveden.** Plán jednosměrné synchronizace vyžaduje samostatné potvrzení trvalého mazání. | `crates/tui/tests/acceptance.rs::scenario_9_sync_reviews_plan_and_requires_explicit_delete_confirmation`. |
| 10 | **Automatické kontroly prošly.** | `cargo fmt --all -- --check`, `cargo check --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` a `cargo build --release` prošly při E9-T02 i znovu při E9-T03; 10 000-entry benchmark také prošel. |

## Audit funkcí označených N

Porovnány byly položky se stavem `N` v `SPEC.md` s akcemi a keymapou TUI,
konfiguračními typy a moduly `crates/`. Audit nenašel uživatelskou akci,
konfigurační položku ani samostatnou implementaci pro zakázané funkce.
Výskyty jejich čísel v komentářích a dokumentaci pouze vysvětlují, že jsou
zakázané (například funkce 191 v synchronizaci). V UI zůstávají textový náhled
a externí editor oddělené; interní editor/prohlížeč, obrázkové/PDF náhledy,
Git diff a Git mutace ani obousměrná synchronizace se nenabízejí.

## Známá omezení a stav E9-T03

- Neproběhly ruční souborové a desktopové scénáře 2–5 ani ruční scénář 9;
  jejich aktuální evidence je automatické pokrytí v uvedených testech.
- Síťový scénář 6 nelze dokončit bez izolovaných testovacích SFTP/SMB služeb.
- Domovský config je read-only, takže nebylo možné ověřit zápis relace ani
  výsledek po restartu. Aplikace omezení správně oznámila.
- Scénář 7 má automatický integrační test pro explicitní reload změněné i
  neplatné konfigurace. Samostatný ruční keypress průchod v desktopovém
  terminálu zatím nebyl proveden.
- E2-T11 (schránka) a E2-T12 (Undo běžných přejmenování/kopií) zůstávají
  částečné/TODO podle `TASKS.md`; konfigurace a uložené filtry se z TUI
  neukládají automaticky do `config.toml`.

**Stav:** E9-T03 je **DONE podle testového ověření**. Všech deset scénářů má
zaznamenaný skutečný výsledek, automatické testy a dostupnost prostředí;
neprovedené live služby a desktopové varianty zůstávají výslovně uvedené
jako omezení. Funkce 162 má automatický integrační reload z palety i přes
výchozí klávesu. E9-T05 ještě vyžaduje čerstvý finální běh podle
[`final-linux-check.md`](final-linux-check.md).
