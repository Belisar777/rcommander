# Bezpečnost spouštění externích programů

Tento dokument popisuje pravidla pro otevření souboru v systémové asociaci
(funkce 202), spuštění nakonfigurovaného externího editoru (funkce 132) a
explicitní spuštění spustitelného souboru (`Run`).

## Společná pravidla

- Všechny externí programy se spouštějí jako `program` + pole argumentů
  (`std::process::Command`), nikdy přes `sh -c` ani jiný shell.
- Do argumentů se nikdy nevkládá neescapovaný text z názvu souboru jako
  součást příkazového řetězce; cesta je vždy samostatný argument `OsStr`,
  takže mezery, středníky, uvozovky ani `$(...)` nemají žádný zvláštní význam.
- Před spuštěním se ověřuje cesta: musí být neprázdná, absolutní a nesmí
  obsahovat NUL bajt. Relativní nebo prázdná cesta se odmítne s chybou a
  žádný proces se nespustí.
- Chybějící program, nenulový návratový kód i chyba metadat se zobrazí jako
  oznámení ve stavovém řádku; aplikace nespadne a nepanikaří.

## `gio open` (Enter na běžném souboru)

- Spouští se `gio open -- <absolutní cesta>` jako program + argumenty.
- Spustitelný soubor (regular file s nastaveným některým execute bitem po
  rozlišení symlinku) se přes GIO **neotevře**; Enter zobrazí oznámení a
  `open_system` jej odmítne i při přímém volání.
- GIO je volané bez shellu; ve výchozím nastavení tak soubor otevírá
  systémová MIME asociace, stejně jako v Nautilu.

## Externí editor (`Ctrl+E`, akce Upravit)

- Konfigurace `[external] editor = ["program", "arg", "{path}"]` se předává
  jako program + argumenty. První prvek je vždy program a `{path}` se v něm
  nevyhodnocuje.
- `{path}` se v argumentech nahradí přesně jednou (více i nula výskytů je
  chyba). Nahrazení probíhá nad bajty `OsStr`, takže non-UTF-8 cesty zůstanou
  přesné.
- Interaktivní editor běží před dočasným uvolněním terminálu (raw režim a
  alternativní obrazovka se obnoví) a po jeho skončení se TUI znovu
  inicializuje.

## Explicitní spuštění (`Alt+Enter`, akce Spustit)

- Enter spustitelný soubor nikdy nespustí automaticky.
- `Action::Run` nejprve otevře `ConfirmDialog` s přesnou cestou; teprve
  potvrzení `Enter` vytvoří požadavek na spuštění, `Esc` nic nespustí.
- Spouští se jen pravidelný soubor s execute bitem, s pracovním adresářem
  v jeho nadřazené složce, opět jako program + argumenty bez shellu.
- Terminál se stejně jako u editoru dočasně uvolní a po skončení programu
  obnoví.

## Testy

`crates/app/src/launch.rs` testuje s falešnými skripty `gio` a editoru
v izolovaných dočasných adresářích: předané argumenty (včetně mezer a
shellových metaznaků v cestě), nenulový exit kód, chybějící program, přesně
jedno nahrazení `{path}`, non-UTF-8 cestu, odmítnutí spustitelného souboru
pro GIO, odmítnutí relativní/NUL/prázdné cesty a ověření potvrzeného
spuštění. Žádné skutečné uživatelské soubory se nepoužívají.
