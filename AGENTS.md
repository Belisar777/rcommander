# AGENTS.md

## Účel

Tento soubor stanovuje závazná pravidla pro AI programovacího agenta vyvíjejícího moderního dvoupanelového správce souborů pro Linux v Rustu, inspirovaného Midnight Commanderem.

**Zdroj pravdy pro funkce je `SPEC.md`.** Tento dokument určuje *jak* pracovat, nikoli nové funkce. Pokud se dokumenty rozcházejí, nepřepisuj zadání vlastním odhadem: zaznamenej rozpor a vyžádej rozhodnutí. Neimplementuj funkce označené v `SPEC.md` jako **Neimplementovat**.

## 1. První kroky v každé relaci

1. Přečti `AGENTS.md`, `SPEC.md`, `PROGRESS.md` a `TASKS.md`, pokud existují.
2. Zkontroluj `git status` a poslední commity. Nepřepisuj neuloženou práci uživatele.
3. Identifikuj právě schválenou etapu a nejbližší nedokončený úkol.
4. Prohlédni jen související moduly a testy; nenačítej bezdůvodně celý repozitář do kontextu.
5. Před úpravami stručně uveď cíl, dotčené soubory, plán testů a případná rizika.
6. Pokud etapa není výslovně určena, začni etapou 0 podle `SPEC.md`. Nepokračuj automaticky do další etapy po dokončení aktuální.

## 2. Rozsah a způsob práce

- Pracuj vždy na **jedné etapě** a v ní na **jednom malém, ověřitelném úkolu**.
- Rozděl velké úkoly na dílčí kroky s jasným výstupem, například rozhraní backendu, výpis adresáře, kopírování souboru, testy kopírování a teprve poté kopírování adresářů.
- Přednost má jednoduchý, čitelný a udržovatelný Rust před předčasnou abstrakcí.
- Nepřidávej nové funkce, pluginový systém, framework, alternativní konfigurace, DEB balíčky ani další platformy mimo `SPEC.md`.
- Zachovej stabilní ID funkcí 001–202. V dokumentaci a commitech odkazuj na jejich čísla.
- Funkci neoznačuj jako hotovou, pokud chybí testy nebo je implementace pouze placeholder, mock či `todo!()`.
- Při nejasnostech nejprve hledej odpověď ve specifikaci. U drobných technických detailů zvol bezpečnou variantu a zapiš rozhodnutí do `docs/decisions.md`; u změny chování, rozsahu nebo rizikové operace se zeptej uživatele.

## 3. Architektura a Rust

- Dodržuj vrstvy definované v `SPEC.md`: jádro, lokální/vzdálené backendy, archivy, přejmenování, vyhledávání, konfigurace, TUI a aplikace.
- Jádro musí být testovatelné bez terminálu a bez síťového připojení.
- TUI nesmí blokovat při kopírování, síťových přenosech, vyhledávání nebo výpočtu velikosti adresářů.
- Používej typované chyby a explicitní návratové hodnoty `Result`; neignoruj chyby a nepoužívej `unwrap()`/`expect()` v běžných produkčních cestách bez zdůvodnění.
- Preferuj standardní knihovnu a již schválené závislosti. Novou crate přidej pouze s konkrétním důvodem; zkontroluj údržbu, licenci a bezpečnost.
- Neprováděj rozsáhlý refactoring fungujícího kódu v rámci nesouvisejícího úkolu.
- Nepřidávej globální mutable state ani zbytečné kopírování velkých dat.
- Při práci s cestami respektuj Linux, Unicode i názvy, které nejsou validní UTF-8; nepředpokládej, že všechny cesty lze bezpečně převést na `String`.

## 4. Klávesnice a uživatelské rozhraní

- Výchozí ovládání nesmí vyžadovat F1–F10. Zachovej Tab pro přepínání panelů, Enter pro kontextovou akci a dostupnost všech operací z příkazové palety.
- Klávesové kombinace musí být konfigurovatelné v TOML; konflikty detekuj a srozumitelně oznamuj.
- Původní ovládání MC je pouze volitelný profil.
- Barvy přebírej z terminálu. Nevytvářej samostatný systém témat ani ikony Nerd Fonts.
- Enter na běžném souboru musí použít systémovou asociaci MIME přes GIO (`gio open`), nikoli interní prohlížeč. Neprováděj implicitně spustitelné soubory.
- Nepřidávej interní editor, PDF/obrázkové náhledy, strom adresářů ani více záložek.

## 5. Bezpečnost dat je důležitější než rychlost

- Nikdy tiše nemaž, nepřepisuj ani nepřesouvej uživatelská data.
- Destruktivní operace vyžadují odpovídající potvrzení a přesné zobrazení cíle; koš není součástí zadání.
- U kopírování používej, pokud to backend umožňuje, dočasný cílový soubor a bezpečné dokončení. Při selhání zachovej původní data.
- Přesun mezi různými backendy znamená nejprve úspěšné kopírování a ověření, potom odstranění zdroje.
- Hromadné přejmenování musí mít náhled, kontrolu kolizí a spolehlivý plán Undo. Testuj i výměnu názvů A ↔ B.
- Při extrakci archivů blokuj traversal (`../`), absolutní cesty, nebezpečné odkazy a nepřiměřenou expanzi dat.
- Ověřuj TLS certifikáty a SSH host keys. Hesla ani tokeny neukládej do TOML, logů nebo Git repozitáře.
- Externí programy spouštěj jako program + argumenty, bez implicitního shellu a bez nebezpečné interpolace cest.
- Nikdy nepoužívej skutečné uživatelské adresáře, servery nebo produkční data pro destruktivní testy. Používej `tempfile`, fixtures a izolované testovací služby.

## 6. Povinné testování

Po každém dokončeném úkolu spusť podle dostupného stavu projektu:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

- Pokud workspace ještě neexistuje, nejprve jej vytvoř v etapě 0.
- Opravuj příčinu chyby, nikoli test jen proto, aby prošel.
- Nemaž ani nevypínej testy, neumlčuj Clippy plošně a nezaměňuj chybný výsledek za úspěch.
- U každé funkce přidej testy běžného průchodu, chybového stavu a relevantních okrajových případů.
- U operací se soubory testuj existující cíl, chybějící oprávnění, přerušení, neplatné názvy a prázdný výběr.
- Síťové integrační testy odděl od rychlých offline testů a jasně popiš jejich spuštění.
- Před uzavřením etapy sestav release binárku: `cargo build --release`.
- Když příkaz nemůžeš spustit nebo selže, zapiš přesně proč. Nikdy netvrď, že testy prošly bez jejich skutečného spuštění.

## 7. Git a změny

- Před prací zkontroluj `git status`; zachovej cizí necommitnuté změny.
- Jeden logický dokončený úkol = jeden malý commit, **pokud máš výslovné oprávnění vytvářet commity**. Jinak připrav změny a navrhni commit message.
- Příklad zprávy: `feat(rename): add collision preview [051,052,072]`.
- Neprováděj `git reset --hard`, `git clean -fd`, force push, rebase sdílené historie ani mazání větví bez výslovného souhlasu.
- Nepřidávej do repozitáře tajné údaje, soubory s hesly, velké build artefakty ani osobní data.
- Pokud úkol vyžaduje zásah do nesouvisejícího modulu, vysvětli důvod před změnou.

## 8. Práce s kontextem a bezplatnými modely

- Předpokládej omezené kontextové okno a možnost přerušení relace. Stav musí být obnovitelný ze souborů, ne z paměti chatu.
- `SPEC.md` je neměnný zdroj požadavků, dokud jej uživatel neschválí změnit.
- `TASKS.md` obsahuje etapy, malé úkoly, ID funkcí, závislosti a akceptační kritéria.
- `PROGRESS.md` obsahuje aktuální etapu, poslední dokončený úkol, změněné soubory, výsledky testů, blokery a doporučený další krok.
- Po každém dokončeném úkolu aktualizuj `PROGRESS.md` a stav úkolu v `TASKS.md`.
- Při ukončení relace napiš krátký handoff: co funguje, co není hotovo, co selhalo, jak pokračovat.
- Pokud se stejný problém nepodaří vyřešit po **dvou cílených pokusech**, zastav opakování, shrň chybu a navrhni změnu postupu nebo kontrolu jiným modelem.
- Neposílej zbytečně celé soubory modelu, pokud stačí relevantní funkce, rozhraní a test.

## 9. Formát TASKS.md

Každý úkol má mít:

- stabilní ID úkolu, například `E1-T03`;
- příslušná ID funkcí ze `SPEC.md`;
- stručný cíl a rozsah;
- závislosti;
- konkrétní soubory nebo moduly;
- akceptační kritéria a testy;
- stav: `TODO`, `IN_PROGRESS`, `BLOCKED`, `DONE`.

Úkol nesmí být `DONE`, pokud neprošly jeho akceptační testy.

## 10. Formát PROGRESS.md

Udržuj stručný, aktuální dokument s těmito sekcemi:

1. **Aktuální etapa a úkol**
2. **Dokončeno** (s ID funkcí a odkazy na commity, pokud existují)
3. **Rozpracováno**
4. **Výsledky posledních testů** (příkazy a výsledek)
5. **Známé chyby a blokery**
6. **Technická rozhodnutí** (odkaz do `docs/decisions.md`)
7. **Další konkrétní krok**

Nevydávej odhad za hotovou implementaci.

## 11. Dokončení úkolu a etapy

Před oznámením dokončení:

1. Porovnej implementaci s relevantními ID funkcí ve `SPEC.md`.
2. Zkontroluj, že nepřibyly zakázané funkce.
3. Spusť povinné testy a zaznamenej jejich výsledek.
4. Aktualizuj `TASKS.md`, `PROGRESS.md` a případně `docs/decisions.md`.
5. Vypiš změněné soubory, hotové funkce, známá omezení a přesný další krok.
6. Po dokončení etapy **zastav a vyžádej schválení pokračování**. Nezahajuj další etapu automaticky.

## 12. První zadání po načtení tohoto souboru

Pokud repozitář ještě neobsahuje projekt, proveď **pouze etapu 0**:

1. Založ Rust workspace odpovídající architektuře v `SPEC.md`.
2. Vytvoř minimální spustitelnou binárku bez předstíraných funkcí.
3. Přidej `.gitignore`, `README.md`, `config.example.toml` a základní testy.
4. Vytvoř `TASKS.md`, `PROGRESS.md`, `docs/architecture.md` a `docs/decisions.md`.
5. Ověř `cargo fmt`, `cargo check`, `cargo clippy`, `cargo test` a `cargo build --release`.
6. Shrň výsledek a zastav. **Etapu 1 nezačínej bez dalšího pokynu.**
