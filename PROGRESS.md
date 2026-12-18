# PROGRESS.md

## 1. Aktuální etapa a úkol

- **Etapa:** 3 — Chytré hromadné přejmenování (E3-T01…E3-T05 hotové;
  etapa 3 dokončena, čeká na výslovné schválení etapy 4).
- **Poslední dokončený úkol:** E3-T05 — akceptační scénář, dokumentace
  a regresní ověření (funkce 051–057, 059–065, 070–072); předtím E3-T04 —
  TUI dialog, živý náhled a Undo, E3-T03 — provedení plánu, obnova a Undo
  dávky, E3-T02 — náhled, kolize a dvoufázový plán, E3-T01 — pravidla.
- **Další úkol:** etapa 4 — až po výslovném schválení uživatele.
- **Stav etapy:** hromadné přejmenování je implementované od čistých pravidel
  přes validovaný náhled a dvoufázové provedení až po modální dialog, Undo
  a obnovu panelu. Funkce 058 (regex) a 066–069 nejsou implementované
  (Neimplementovat). Etapy 0–2 zůstávají uzavřené a regresně zelené.

## 2. Dokončeno

### Etapa 3 — Hromadné přejmenování

| Úkol | Výstup |
|---|---|
| E3-T01 | Pravidla hromadného přejmenování (funkce 051, 053–057, 059–065, 070): `crates/rename/src/rules.rs` s `Rule` (prefix, suffix, číslování se začátkem a šířkou, nahrazení a odstranění podřetězce, malá/velká písmena, odstranění diakritiky přes `unicode-normalization`, mezery → pomlčky, odstranění nežádoucích znaků, změna přípony, datum z času změny), řetězení v pořadí, vlastní UTC formátování `%Y %m %d %H %M %S %%`, typované `RuleError` a testy každého pravidla, řetězení a chybových vstupů. |
| E3-T02 | Náhled, kolize, duplicity a plán (funkce 052, 072): `crates/rename/src/plan.rs` s `Candidate`, `PreviewEntry`, `RenamePlan`, `PlanError`; ověření UTF-8, neplatných názvů, duplicit zdrojů i cílů, kolizí s existujícími/nezměněnými položkami a plán přes unikátní `.rcommander-rename-tmp-N` pro každou měněnou položku (cyklus A ↔ B i řetěz A → B → C); `build_undo_plan` pro opačný plán s kontrolou kolizí. |
| E3-T03 | Provedení, obnova a Undo (funkce 051, 071): `crates/rename/src/execute.rs` volá backend vždy s `replace == false`, při chybě obnovuje dokončené kroky v opačném pořadí a vrací `ExecutionFailure`, `RecoveryIssue` a přesný `ItemState`; `crates/core/src/journal.rs` rozšířen o `BatchRenameRecord`/`record_batch_rename`/`batch_rename()`; testy s `TempDir` pokrývají úspěch, swap, chybu první i druhé fáze, neúplnou obnovu a Undo. |
| E3-T04 | TUI dialog, náhled a Undo (funkce 051, 052, 071, 072): `BatchRenameDialog` s přidáním/úpravou/mazáním/řazením pravidel a živým náhledem, `Action::BatchRename` (`Ctrl+Shift+R`) nad označenými nebo aktuální položkou, `Action::Undo` (`Ctrl+Z`), provedení přes backend v event loopu, obnova panelu, hlášení přesného stavu po selhání, odmítnutí kolizního Undo s cestou a vyčištění journalu po trvalém mazání; keymapa, model, `config.example.toml` a vykreslení dialogu. |
| E3-T05 | Akceptační scénář a dokumentace (funkce 051–057, 059–065, 070–072): scénář 4 (`Žlutá fotka 1.jpg`, `Žlutá fotka 2.jpg`, odstranění diakritiky + mezery → pomlčky + prefix, náhled, blokování kolizí, Undo) ověřen v `rcommander-tui` i `rcommander-rename`; aktualizované `README.md`, `docs/architecture.md`, ADR-032 v `docs/decisions.md`, `TASKS.md` a tento soubor. |

Commity etapy 3: E3-T01–T03 `0c82e3f`, E3-T04 `fe2cc1b`, E3-T05
(dokumentace) tento dokumentační commit.

### Etapy 0–2 — Kostra, TUI/konfigurace a lokální soubory

Etapa 0: commity `cecb683`, `8d98fe9`. Etapa 1: E1-T01 `5ef511f`,
E1-T02 `4cb51be`, E1-T03 `c87ddd8`, E1-T04 `6aa2872`,
E1-T05 `d00f801`, E1-T06 `5c677bc`, E1-T07 `18816c9`,
E1-T08 `3254cfb`, E1-T09 `4f6d9e9`. Etapa 2: E2-T01 `4f9d391`,
E2-T02 `290bfdf`, E2-T03 `ddc2594`, E2-T04 `6fe22e2`, E2-T05 `964a611`,
E2-T06 `2344e2a`, E2-T07 `da425c0`, E2-T08 `ccece87`,
E2-T09 `10acc5e`, E2-T10 `924eabf`, E2-T11 `123a0ef`,
E2-T12 `9de391e`, E2-T13 `447f1d0`.
Podrobný výčet etap 0–2 je v historii souboru a v `TASKS.md`.

## 3. Rozpracováno

Nic. Etapa 3 je uzavřená a čeká na schválení pokračování etapou 4.

## 4. Výsledky posledních testů

Prostředí: Ubuntu 26.04, `rustc 1.93.1`, `cargo 1.93.1`. Systém nemá
nainstalovaný `rustfmt` ani `clippy`; oba nástroje byly rozbaleny z balíčků
`rustfmt-1.93` a `rust-1.93-clippy` do
`/tmp/opencode/rust-tools/usr/lib/rust-1.93/bin` a přidány do `PATH`.

| Příkaz | Výsledek |
|---|---|
| `cargo fmt --all -- --check` | OK |
| `cargo check --workspace --all-targets` | OK |
| `cargo clippy --workspace --all-targets -- -D warnings` | OK, 0 varování |
| `cargo test --workspace` | OK, **608 testů** prošlo, 0 selhalo |
| `cargo build --release` | OK, `target/release/rcommander` |

Nové testy etapy 3 (44 nad rámec 564 z etapy 2):

- `crates/rename/src/rules.rs`: každé pravidlo, pořadí řetězení, diakritika
  včetně scénáře 4, číslování s nulami a překročením šířky, UTC datum
  (přestupný den i epoch), prázdné podřetězce, neplatné/neúplné formáty data,
  chybějící čas změny, neplatná přípona a přetečení číslování;
- `crates/rename/src/plan.rs`: náhled starý → nový a příznak změny, cyklus
  A ↔ B, řetěz A → B → C, sebe-přejmenování, kolize s existující i nezměněnou
  položkou, duplicity zdrojů/cílů, neplatné názvy (prázdný, `.`, `..`, `/`,
  NUL, řídicí znaky), non-UTF-8 vstup, chyby pravidel, generování unikátních
  dočasných názvů, Undo plán a kolize při návratu;
- `crates/rename/src/execute.rs`: úspěch přes `TempDir` s kontrolou
  `replace == false`, výměna A ↔ B se zachováním obsahu, selhání první
  i druhé fáze s obnovou, neúplná obnova s přesným stavem a opakované Undo;
- `crates/core/src/journal.rs`: uložení a přečtení dávky, `can_undo`,
  nahrazení předchozí dávky jinou operací a čištění journalu;
- `crates/tui/src/batch_rename_dialog.rs`: přidávání pravidel z nabídky,
  parametry číslování/nahrazení/přípony/data, neplatné parametry, úprava,
  mazání a řazení, zrušení, živý náhled, prázdná pravidla, beze změn
  a kolize;
- `crates/tui/src/input.rs`: mapování `BatchRenameInput` včetně ignorování
  zkratek;
- `crates/tui/src/app.rs`: otevření nad označenými/aktuálními položkami,
  požadavek po potvrzení, uzavření a zaznamenání výsledku, odmítnutí při
  chybě, Undo požadavek, modalita vůči akcím a myši;
- `crates/tui/src/lib.rs`: scénář 4 přes `LocalBackend` (náhled → provedení →
  Undo → nedostupné Undo), blokování kolizí, odmítnutí kolizního Undo
  s přesnou cestou a úspěšné opakování po odstranění překážky, selhání dávky
  s obnovou a přesným stavem, vyčištění Undo po trvalém mazání;
- `crates/tui/src/ui.rs`: vykreslení pravidel, náhledu, chyby kolize
  a malého terminálu bez paniky;
- `crates/config`: akce `BatchRename`/`Undo`, výchozí vazby
  `Ctrl+Shift+R`/`Ctrl+Z`, počet 37 vazeb a klíče v `config.example.toml`.

## 5. Známé chyby a blokery

- Žádné známé selhávající testy ani blokery.
- Vědomé omezení etapy 3: hromadná pravidla odmítnou non-UTF-8 názvy
  s přesnou položkou (jednotlivé přejmenování přes `Ctrl+R` je nadále umí);
  datum používá pouze UTC a tokeny `%Y %m %d %H %M %S %%`; přejmenování je
  synchronní v event loopu (fronta operací patří do etapy 7).

## 6. Technická rozhodnutí

Všechna rozhodnutí jsou v `docs/decisions.md`; pro etapu 3 je klíčové
**ADR-032 — Hromadné přejmenování, dvoufázový plán a Undo dávky** (čistý
engine bez I/O, `unicode-normalization` pro diakritiku, vlastní UTC datum bez
`chrono`, vždy `replace == false` a dočasné názvy, journal pro poslední dávku
a odmítnutí kolizního Undo s přesnou cestou). Architektura je popsaná
v `docs/architecture.md`.

## 7. Další konkrétní krok

Vyžádat si výslovné schválení etapy 4 (hledání, filtry, duplicity a velikosti
adresářů podle `SPEC.md`) a teprve potom rozčlenit její úkoly v `TASKS.md`.
