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
| `Esc` | zavření dialogu/overlay, zrušení příkazového řádku nebo ukončení aplikace |
| `Ctrl+C` | při editaci příkazového řádku zruší vstup bez spuštění; jinak vždy okamžité ukončení |
| `Alt+Left`/`Alt+Right` | historie adresářů vzad/vpřed |
| `Alt+H` | skryté soubory |
| `Alt+S` | cyklus řazení (název/velikost/datum/přípona) |
| `Ctrl+F` | rychlý filtr názvů |
| `Alt+B` | oblíbené adresáře |
| `Alt+I` | informace o položce |
| `Alt+C` | dialog konfigurace |
| `Alt+Shift+U` | znovu načíst a ověřit `config.toml` za běhu |
| `Alt+Shift+L` | integrovaný příkazový řádek na spodním řádku |
| `Ctrl+P` | příkazová paleta |
| `Ctrl+/` | nápověda klávesových zkratek |
| `Alt+Shift+F` | spustit příkaz s označenými soubory jako argumenty |

Reload konfigurace načte a validuje aktuální `config.toml` bez restartu.
Při chybě zůstane aktivní poslední platná konfigurace. Stejná akce je
dostupná jako `Reload configuration` v paletě; automatické sledování souboru
neprobíhá.

### Příkaz nad výběrem (`Alt+Shift+F`)

Akce otevře spodní příkazový řádek označený `Command + files:`. Zadej
program a jeho běžné argumenty; označené cesty se připojí na konec jako
samostatné argumenty. Když není nic označeno, předá se aktuální položka.
Skript lze spustit jako program se shebangem nebo přes interpreter, například
`bash ./process.sh`; shellové rozšíření neprobíhá. Explicitní forma `!` se
v tomto režimu odmítne. Akce je dostupná také z palety a vazbu lze změnit
v `[keybindings].run_command_with_selection`.

### Externí shell a terminál

| Výchozí klávesa | Akce |
|---|---|
| `Alt+Shift+H` | otevřít výchozí interaktivní shell |
| `Alt+Shift+B` | otevřít Bash |
| `Alt+Shift+Z` | otevřít Zsh |
| `Alt+T` | otevřít nový terminál v adresáři aktivního panelu |

Vazby lze změnit v `[keybindings]`; všechny akce jsou také v příkazové
paletě. Příkazy se nastavují v `[external]` jako pole programu a literálních
argumentů. Výchozí shell bere program z `[external].shell`, jinak `$SHELL`,
a při jeho absenci použije `/bin/sh`. Cesta se předává jako pracovní adresář
procesu; u terminálu lze `{path}` vložit nejvýše jednou do argumentu.
Neprobíhá shellová interpolace. Před spuštěním se TUI uvolní a po návratu
obnoví; chybu spuštění nebo nenulový exit zobrazí jako oznámení. Read-only
režim tyto akce odmítá, protože externí procesy nejsou aplikací omezené.

### Integrovaný příkazový řádek (`Alt+Shift+L`)

Příkaz se zadává na spodním stavovém řádku aktivního lokálního panelu;
výchozí vazbu `command_line` lze změnit v `[keybindings]` a akce je
dostupná i v paletě. Platí pouze pro lokální panely (vzdálený panel
zobrazí odmítnutí). Během editace vlastní klávesnici řádek, takže akce
panelů se nespouštějí:

- `Enter`: ověří syntaxi a předá příkaz event loopu k synchronnímu spuštění
  (terminál se před programem uvolní a po něm obnoví); pracovním adresářem
  je aktuální adresář aktivního panelu.
- `Esc` nebo `Ctrl+C`: zruší vstup bez spuštění a bez zápisu do historie;
  `Ctrl+C` je v tomto režimu jediná výjimka z globálního okamžitého
  ukončení.
- `Up`/`Down`: procházejí historii příkazů (oddělenou od historie
  adresářů), `Down` za nejnovějším příkazem obnoví rozdělaný text.
- `Tab`: doplní aktuální token cesty v adresáři aktivního panelu; společný
  prefix více kandidátů prodlouží, při nejednoznačnosti zobrazí oznámení.
  Skryté položky se nabízejí jen při prefixu začínajícím tečkou; mezery a
  metaznaky se escapují zpětným lomítkem a non-UTF8 bajty zůstanou beze
  změny.
- `Left`/`Right`/`Home`/`End`, `Backspace`/`Delete`: pohyb kurzoru
  a editace včetně Unicode znaků a raw bajtů.

Běžný příkaz (`program arg1 arg2`) se parsuje bez shellu: bílé znaky
oddělují argumenty, jednoduché uvozovky zachovají každý bajt, dvojité
uvozovky povolí escape zpětným lomítkem a zpětné lomítko mimo uvozovky
zachová následující bajt. Žádné proměnné, glóby, redirekce ani substituce
se neinterpretují. Explicitní shell je jen vědomý příkaz začínající `!`
(např. `!echo hi | wc -c`), který se předá jako jediný argument `sh -c`;
stavový řádek jej označí `Shell (explicit):`. V read-only režimu se příkaz
odmítne s oznámením a varováním `READ-ONLY · external shells unrestricted`
a nezapíše se do historie. Chyby syntaxe, chybějící program i nenulový
exit zůstanou viditelné jako oznámení na stavovém řádku; neplatný příkaz
ponechá řádek otevřený k opravě.

## Soubory a výběr

| Klávesa | Akce |
|---|---|
| `Alt+M` / `Alt+R` / `Alt+V` | výběr maskou / regexem / invertovat viditelné |
| `Ctrl+N` / `Alt+N` | nový prázdný soubor / adresář |
| `Ctrl+R` / `Ctrl+Shift+R` | přejmenování / hromadné přejmenování |
| `Ctrl+Z` | Undo poslední vratné dávky |
| `Alt+D` / `Alt+P` / `Delete` | kopie / přesun / trvalé mazání |
| `Alt+Shift+C` / `Alt+Shift+P` / `Alt+Shift+M` | kopírovat název / absolutní cestu / názvy označených do schránky (částečná implementace: `wl-copy`/`xclip` místo OSC 52, chyby se hlásí jako úspěch — viz `TASKS.md` E2-T11) |
| `Ctrl+L` / `Alt+L` | symbolický / pevný odkaz |
| `Alt+X` / `Alt+O` | oprávnění / vlastník |
| `Ctrl+E` | otevřít v externím editoru |
| `Alt+Enter` | potvrzené spuštění spustitelného souboru |

## Vyhledávání, metadata a náhled

| Klávesa | Akce |
|---|---|
| `Ctrl+S` | dialog hledání a metadat |
| `Alt+Q` | rychlý náhled aktuální položky v druhém panelu |
| `Alt+Y` | jednosměrná synchronizace adresářů panelů s náhledem plánu |

### Synchronizace adresářů (`Alt+Y`)

`Alt+Y` (nebo stejnojmenná položka palety) nejprve na pozadí porovná oba
lokální adresáře panelů, přičemž aktivní panel je zdroj a druhý panel cíl.
Dialog zobrazí přesné zdrojové a cílové cesty a typ každé změny (`copy`,
`update`, `delete`), počet konfliktů a chyb. Plán s konfliktem nebo chybou
nelze potvrdit. Enter na kopírovacím/aktualizačním plánu spustí ověřené
kopírování na pozadí; pokud plán obsahuje trvalé smazání cíle, první Enter
pouze otevře samostatné potvrzení se seznamem přesných cílových cest a
teprve druhý Enter smazání potvrdí a plán spustí. `Esc` v kterékoliv fázi
zavře dialog bez změny dat. Obousměrná synchronizace (funkce 191) není
dostupná a synchronizace je omezená na lokální panely bez překrývajících se
adresářů.

## Archivy

| Klávesa | Akce |
|---|---|
| `Ctrl+Shift+E` | extrakce označených/aktuálních položek archivu (nebo celého archivu pod kurzorem) do druhého panelu |
| `Ctrl+Shift+A` | vytvoření ZIP archivu z obsahu aktivního adresáře v druhém panelu |
| `Alt+Shift+A` | přidání označených položek do vybraného/označeného archivu |
| `Alt+Shift+T` | test integrity vybraného/označeného archivu |

Všechny čtyři akce jsou dostupné i z příkazové palety (`Ctrl+P`). Zápisové
akce (`extract`, `create`, `add`) jsou v režimu pouze pro čtení
(`[general] read_only = true`) odmítnuty srozumitelným oznámením ještě před
spuštěním pracovního vlákna; test integrity a čtení archivu zůstávají
povolené. Extra archivy (`7z`, `RAR`) vyžadují nainstalovaný `7z`/`unrar`;
chybějící nástroj je chyba s přesnou cestou, ne pád.

### Virtuální panel archivu

`Enter` na soubor s archivem (nebo obsah rozpoznaný podle magic bytes)
otevře read-only virtuální panel s obsahem archivu. Původní panel zůstane
nedotčený, takže `Esc` se vrátí do stejného panelu se zachovanými značkami,
kurzorem i rychlým filtrem.

- `Up`/`Down`, `PageUp`/`PageDown`, `Home`/`End`: navigace v aktuálním
  adresáři archivu.
- `Enter`: vstup do adresáře archivu; u souboru jen oznámení, že je potřeba
  jej nejprve extrahovat (žádný interní prohlížeč).
- `Space`: označení/odznačení aktuální položky (značky se drží podle relativní
  cesty archivu i po změně adresáře).
- `Backspace`: návrat do nadřazeného adresáře uvnitř archivu.
- `Esc`: zavření panelu archivu a návrat do původního panelu.
- `Ctrl+P`: příkazová paleta; `Ctrl+Shift+E` extrahuje označené položky (bez
  značek aktuální položku) do adresáře druhého panelu na pozadí. Chyby zůstanou
  v panelu a nesou přesnou cílovou cestu.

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
  konfigurace (`[search].saved_filters`); do souboru `config.toml` se změna
  zatím nezapisuje (platí jen pro běžící relaci).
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

## Vzdálené systémy a přenosy

| Klávesa | Akce |
|---|---|
| `Alt+K` | dialog uložených profilů připojení (`[connections] profiles`) |
| `Alt+Shift+D` | kopírovat vybranou položku do druhého panelu přes pracovní vlákno |
| `Alt+Shift+X` | zrušit běžící přenos na pozadí |
| `Alt+Shift+S` | pozastavit běžící přenos na bezpečné hranici |
| `Alt+Shift+R` | pokračovat v pozastaveném přenosu |

Všech pět akcí je dostupných i z příkazové palety (`Ctrl+P`) a jejich
zkratky lze přepsat v `[keybindings]`. Dialog profilů se ovládá šipkami
(včetně `PageUp`/`PageDown`, `Home`/`End`), `Enter` připojí vybraný profil
do aktivního panelu a `Esc` dialog zavře. Připojení (včetně klíčenky) běží
v pracovním vlákně, takže TUI zůstává responzivní; úspěch přepne aktivní
panel na vzdálenou cestu `/`, chyba (např. nedostupná klíčenka nebo server)
ponechá panel lokální a zobrazí bezpečné oznámení bez tajných údajů.

Přenos na pozadí zobrazuje průběh a chybový stav ve stavovém řádku;
`Alt+Shift+X` požádá o kooperativní zrušení a zachová zdroj i původní cíl.
`Alt+Shift+S` pozastaví běžící přenos na dalším bezpečném checkpointu, takže
se přestanou číst další data a dočasný staging zůstane izolovaný od
původního cíle; `Alt+Shift+R` pokračuje ve stejné operaci od tohoto bodu.
Pozastavit nelze ještě nezařazenou (queued) položku a opakovaná pauza nebo
resume vrátí srozumitelné oznámení. Pokud přenos skončil nebo byl přerušen,
lze jej znovu bezpečně spustit či navázat jen tehdy, když oba backendy
deklarují `Capabilities::resume`; jinak `ensure_resume_supported` vrátí
typovanou chybu `Unsupported` s důvodem a data se nemění (vestavěné backendy
`resume = false` poctivě uvádějí). Kopírování `Alt+D` otevírá dialog kopie
v rámci backendu aktivního panelu; `Alt+P` přesune vybranou položku do
druhého panelu a při rozdílných backendech použije stejný transfer worker na
pozadí. Vzdálené panely odmítají lokální otevření/editor/spuštění/náhled/
hledání/archivy s jasným oznámením a zápisy závislé na `Capabilities` (např.
práva, symbolické odkazy) vrátí srozumitelný důvod, pokud je backend
nepodporuje.
