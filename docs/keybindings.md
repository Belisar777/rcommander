# Klávesové zkratky a dialogy

Výchozí profil `default` nikdy nepoužívá `F1`–`F10`; všechny akce jsou
dostupné z příkazové palety (`Ctrl+P`). Profil `mc` je volitelný a funkční
klávesy povoluje. Zkratky lze přepsat v `[keybindings]`; konflikty validace
odmítne s názvem obsazené akce.

## Panely a navigace

| Klávesa | Akce |
|---|---|
| `Tab` | přepnutí aktivního panelu |
| `Up`/`Down`, `PageUp`/`PageDown`, `Home`/`End` | pohyb kurzoru |
| `Enter` | otevření položky / vstup do adresáře / GIO otevření souboru |
| `Backspace` | nadřazený adresář |
| `Space` | označení nebo odznačení položky |
| `Esc` | zavření dialogu/overlay nebo ukončení aplikace |
| `Ctrl+C` | vždy okamžité ukončení |
| `Alt+Left`/`Alt+Right` | historie adresářů vzad/vpřed |
| `Alt+H` | skryté soubory |
| `Alt+S` | cyklus řazení (název/velikost/datum/přípona) |
| `Ctrl+F` | rychlý filtr názvů |
| `Alt+B` | oblíbené adresáře |
| `Alt+I` | informace o položce |
| `Alt+C` | dialog konfigurace |
| `Ctrl+P` | příkazová paleta |

## Soubory a výběr

| Klávesa | Akce |
|---|---|
| `Alt+M` / `Alt+R` / `Alt+V` | výběr maskou / regexem / invertovat viditelné |
| `Ctrl+N` / `Alt+N` | nový prázdný soubor / adresář |
| `Ctrl+R` / `Ctrl+Shift+R` | přejmenování / hromadné přejmenování |
| `Ctrl+Z` | Undo poslední vratné dávky |
| `Alt+D` / `Alt+P` / `Delete` | kopie / přesun / trvalé mazání |
| `Ctrl+L` / `Alt+L` | symbolický / pevný odkaz |
| `Alt+X` / `Alt+O` | oprávnění / vlastník |
| `Ctrl+E` | otevřít v externím editoru |
| `Alt+Enter` | potvrzené spuštění spustitelného souboru |

## Vyhledávání, metadata a náhled

| Klávesa | Akce |
|---|---|
| `Ctrl+S` | dialog hledání a metadat |
| `Alt+Q` | rychlý náhled aktuální položky v druhém panelu |

### Dialog hledání (`Ctrl+S`)

- `Up`/`Down` nebo `Left`/`Right`: předchozí/další režim (název, maska,
  obsah, regex, velikost, datum, přípona, duplicity, prázdné adresáře,
  největší soubory, využití disku, volné místo, analýza místa, porovnání
  adresářů, porovnání souborů).
- `Tab`/`Shift+Tab`: další/předchozí pole včetně zaškrtávacích voleb
  `Recursive` a `Include hidden` a pole názvu ukládaného filtru.
- `Space`: přepnutí zaškrtávací volby nebo mezera v textovém poli.
- `Backspace`: smazání posledního znaku aktivního textového pole.
- `Enter`: validace a spuštění požadavku v pracovním vlákně.
- `Ctrl+S`: validace a uložení filtru jako `SavedFilter` do běžící
  konfigurace (do TOML se zapíše při jejím uložení).
- `Esc`: zavření dialogu bez spuštění.

V dialogu nelze použít `F1`–`F10`; neplatný regex, prázdný dotaz nebo
neplatná velikost/datum zůstanou v dialogu s chybou a nic nespustí.

### Virtuální panel výsledků

- `Up`/`Down`, `PageUp`/`PageDown`, `Home`/`End`: navigace mezi výsledky.
- `Enter`: otevření umístění výsledku v aktivním panelu (adresář se navštíví,
  soubor se zaměří; podle potřeby se načte jeho adresář).
- `Esc`: zavření panelu bez ukončení aplikace.
- Prázdný výsledek zobrazí `No results.`; chyby zůstanou v panelu a nesou
  přesnou cestu.

### Rychlý náhled (`Alt+Q`)

Zobrazí textový nebo metadatový náhled aktuální položky v druhém panelu.
`Esc` nebo druhý stisk `Alt+Q` náhled zavře; jiná akce jej nejprve zavře
a teprve potom provede svou činnost. Binární soubory, obrázky a PDF se
zobrazují jen jako metadata, žádný interní prohlížeč se nespouští.
