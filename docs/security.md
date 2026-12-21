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

## Archivy

Archivy jsou zpracovávány v `crates/archive` (funkce 090–093, 095–096,
099–103, 105–107). RAR je pouze čtení a extrakce; tvorba RARu je zakázaná
(096).

- **Detekce a validace:** formát se určuje podle magic bytes, ne podle
  přípony. Před jakýmkoli zápisem se načtou a ověří všechny položky:
  odmítají se traversal (`../`), absolutní cesty, NUL bajty, nepodporované
  typy položek a symbolické odkazy mířící mimo kořen archivu. Platí
  konfigurovatelné limity `max_items`, `max_total_bytes` a
  `max_archive_size`, které se kontrolují před nebo průběžně bez překročení.
- **Extrakce:** zapisuje se jen do cílového adresáře, rodičovské složky se
  kontrolují proti symlinkům, data se streamují přes dočasný soubor
  `.rcommander-tmp-<pid>-<counter>` (mode 0600, `O_EXCL`) a cíl se dokončí
  atomicky (pevný odkaz bez přepisu, nebo `rename` při `overwrite`).
  Existující cíl bez `overwrite` se nepřepíše; při chybě se dočasná data
  uklidí. `read_only` odmítne všechny zápisy ještě před přístupem k cíli.
  Symlinky se vytvoří jen po ověření cíle a jen při `preserve_symlinks`.
- **Tvorba a přidání:** archiv se vytvoří do dočasné cesty v cílové složce,
  ověří se a teprve potom se nainstaluje (`hard_link` bez přepisu nebo
  `rename` s `overwrite`). Přidání do existujícího archivu probíhá vždy
  bezpečným přebalením přes staging; původní archiv se přímo neupravuje a
  při chybě zůstane byte-for-byte nedotčený.
- **Externí nástroje:** `7z` a `unrar` se spouštějí jako program + pole
  argumentů bez shellu, se zavřeným stdin a s cestami jako samostatnými
  argumenty. Chybějící program je typovaná chyba
  `ExternalProgramNotFound`, ne pád. Nenulový exit externího programu je
  vždy chyba; test integrity nikdy nepředstírá úspěch.
- **Hesla:** heslo se předává externím nástrojům jako jediný argument
  `-p<heslo>` (bez hesla `-p-`, které zakáže interaktivní dotaz). Heslo se
  nikdy neukládá do TOML, logů ani chybových zpráv; výstup externích
  programů se před vložením do chyby rediguje (`<redacted>`) a `Debug`
  výstupy voleb zobrazují heslo jen jako `<redacted>`. Chybějící heslo u
  šifrovaného archivu je `PasswordRequired`, špatné heslo `InvalidPassword`;
  u nešifrovaného archivu se heslo ignoruje. TAR/TAR.GZ šifrování
  nepodporují a heslo odmítnou. Poznámka: během běhu `7z`/`unrar` je heslo
  viditelné v seznamu procesů operačního systému (dané jejich CLI).
- **Test integrity:** nativní TAR/TAR.GZ/TAR.XZ a ZIP se čtou celé včetně
  dočtení streamu (gzip CRC/délka, xz checksum, ZIP CRC/AES autentizace);
  7z/RAR se ověřují přes `7z t`/`unrar t`. Poškození nebo zkrácení vrací
  `IntegrityFailed` s cestou k archivu.
- **TUI a read-only:** `Enter` otevře archiv jen pro čtení ve virtuálním
  panelu; původní panel se nemění. Extrakce, tvorba a přidání se spouštějí
  na pozadí přes pracovní vlákno a kanál. Režim pouze pro čtení
  (`general.read_only = true`) tyto zápisové akce odmítne ještě před
  spuštěním workeru srozumitelným oznámením; čtení archivu a test integrity
  zůstávají povolené. Chyby workeru i panelu nesou přesnou cestu. Úplné
  vynucení read-only pro všechny zápisy aplikace patří do etapy 7 (198).

## Testy

`crates/app/src/launch.rs` testuje s falešnými skripty `gio` a editoru
v izolovaných dočasných adresářích: předané argumenty (včetně mezer a
shellových metaznaků v cestě), nenulový exit kód, chybějící program, přesně
jedno nahrazení `{path}`, non-UTF-8 cestu, odmítnutí spustitelného souboru
pro GIO, odmítnutí relativní/NUL/prázdné cesty a ověření potvrzeného
spuštění. Žádné skutečné uživatelské soubory se nepoužívají.

Archivy testuje `crates/archive` s deterministickými fixture v
`tests/fixtures/archives/` (README popisuje obsah a regeneraci) a s dočasnými
archivy vytvořenými v `tempfile` (včetně šifrovaných ZIP/7z): bezpečné
čtení, extrakce, tvorba, přebalení, integrita, hesla, limity, traversal,
symlinky, read-only a chybějící nebo selhávající externí nástroje. TUI
integraci archivů pokrývají testy `crates/tui` přes `TestBackend` (vstup do
archivu, navigace, extrakce na pozadí, chybové cesty s přesnou cestou,
klávesové mapování, malý terminál, read-only blokace). Žádná reálná
uživatelská data se nepoužívají.
