# rcommander

Moderní dvoupanelový správce souborů pro Linux v Rustu, inspirovaný Midnight
Commanderem. Zdroj pravdy pro rozsah funkcí je [`SPEC.md`](SPEC.md), pravidla
vývoje popisuje [`AGENTS.md`](AGENTS.md).

## Stav: etapa 8 DONE (E8-T01–T08), etapa 9 IN_PROGRESS (E9-T01–T04 DONE; E9-T05 čeká na závěrečný Ubuntu běh)

Etapa 0 (kostra workspace) a etapa 1 jsou hotové a commitnuté. V etapě 1
vznikla **konfigurační vrstva** a **základ TUI**; etapa 2 přidala read-only
backend lokálního souborového systému (E2-T01), skutečný výpis adresáře
v obou panelech (E2-T02), dávkový výběr (E2-T03), bezpečné vytváření
adresářů a prázdných souborů (E2-T04), přejmenování s potvrzením kolizí
(E2-T05), kopírování souborů a adresářů (E2-T06), bezpečný přesun mezi
panely (E2-T07), trvalé mazání s potvrzením (E2-T08) a symbolické a pevné
odkazy (E2-T09). Audit 2026-12-22 však zjistil, že E2-T11 (schránka) a
E2-T12 (Undo běžného přejmenování/kopie) nesplňují svou akceptaci — viz
sekci „Co zatím není implementované“ a `TASKS.md`:

- schéma TOML, výchozí hodnoty, validace, načtení
  z `${XDG_CONFIG_HOME:-~/.config}/rcommander/config.toml`, bezpečný reload;
- klávesové zkratky s profily `default`/`mc` a detekcí konfliktů;
- dvoupanelový terminálový shell (funkce 001, 002, 010, 022): ohraničené
  panely s aktivním panelem, `Tab` přepíná panely, `Esc` ukončí aplikaci,
  `Ctrl+C` ukončí vždy; barvy se berou z terminálu a `NO_COLOR` je respektován;
- navigace a práce s panelem (funkce 002, 004, 005, 006): šipky,
  PageUp/PageDown, Home/End, `Space` pro označení, `Alt+H` pro skryté
  soubory, myš (klik a kolečko) a spodní stavový řádek s pozicí a nápovědou;
- řazení, vlastní sloupce a rychlé filtrování (funkce 007, 008, 009):
  `Alt+S` cyklí řazení aktivního panelu (název/velikost/datum/přípona),
  `panels.columns` volí sloupce `name`/`size`/`date`, `Ctrl+F` otevře
  rychlý filtr názvů;
- historie, oblíbené adresáře a informace o souboru (funkce 012, 013, 016):
  `Alt+Left`/`Alt+Right` prochází historii aktivního panelu, `Alt+B` otevře
  seznam oblíbených adresářů z `[favorites]`, `Alt+I` zobrazí metadata
  aktuální položky;
- příkazová paleta a kontextová nabídka (funkce 003, 020): `Ctrl+P` otevře
  paletu všech akcí keymapy s aktuálními zkratkami a fuzzy filtrováním,
  `Ctrl+/` otevře scrollovatelnou nápovědu klávesových zkratek, pravé tlačítko
  myši otevře kontextovou nabídku panelu/položky;
- dialog konfigurace (funkce 164): `Alt+C` otevře modální dialog pro skryté
  soubory, potvrzení mazání, řazení, sloupce a profil kláves; změny se validují
  a platí jen pro běžící relaci, `config.toml` se nemění;
- výběr a navigace v reálném adresáři (etapa 2): panely vypisují skutečné
  položky s metadaty, `Enter` vstoupí do adresáře, `Backspace` do
  nadřazeného; `Alt+M` vybere podle masky, `Alt+R` podle regexu a `Alt+V`
  invertuje viditelný výběr; `Ctrl+N` vytvoří prázdný soubor a `Alt+N`
  adresář. Vytvoření nikdy nepřepíše existující cíl a nová položka zůstane
  vybraná;
- přejmenování (`Ctrl+R`), kopírování (`Alt+D`), přesun (`Alt+P`) a trvalé
  mazání (`Delete`) v etapě 2: přejmenování a kopie otevřou dialog s novým
  názvem, přesun přenese vybranou položku aktivního panelu do adresáře
  druhého panelu. Kolize vyžaduje potvrzení s přesnou cílovou cestou; kopie
  a přesun mezi souborovými systémy nejprve ověří dokončenou kopii a teprve
  potom odstraní zdroj. Mazání vždy ukáže počet položek a přesný cíl, rekurzivní
  mazání adresáře výslovně zvýrazní, je trvalé bez koše a bez Undo a při
  selhání uprostřed dávky zastaví další mazání s přesnou cestou chyby;
- symbolické (`Ctrl+L`) a pevné (`Alt+L`) odkazy v etapě 2: dialog přijme
  relativní i absolutní cíl a název odkazu, existující cíl nikdy nepřepíše,
  pevný odkaz odmítne adresář a přechod mezi souborovými systémy ohlásí jasnou
  chybou; přerušený symbolický odkaz vznikne jen po výslovném potvrzení;
- otevírání souborů (`Enter`) přes systémovou asociaci `gio open`, explicitní
  otevření v nakonfigurovaném externím editoru (`Ctrl+E`) a potvrzené spuštění
  spustitelného souboru (`Alt+Enter`): vše jako program + argumenty bez
  shellu, spustitelný soubor se Enterem nespustí automaticky;
- chytré hromadné přejmenování v etapě 3 (funkce 051–057, 059–065, 070–072):
  `Ctrl+Shift+R` otevře dialog nad označenými položkami (jinak nad aktuální)
  s pravidly prefix, suffix, číslování se začátkem a šířkou, nahrazení a
  odstranění podřetězce, malá/velká písmena, odstranění diakritiky, mezery →
  pomlčky, odstranění nežádoucích znaků, změna přípony a datum z času změny
  v explicitním UTC formátu. Pravidla se řetězí v zadaném pořadí, živý náhled
  ukazuje starý → nový název, kolize/duplicity/neplatné názvy potvrzení
  zablokují. Provedení používá dočasné názvy a nikdy nepřepisuje; úspěšnou
  dávku lze vrátit pomocí `Ctrl+Z` (Undo), dokud ji nenahradí jiná operace
  nebo trvalé mazání.
- vyhledávání a metadata v etapě 4 (funkce 015, 036, 046, 073–084, 086–089,
  140–142, 145, 180–181, 192–194): `Ctrl+S` otevře modální dialog s režimy
  název, maska, obsah, regex, velikost, datum, přípona, duplicity, prázdné
  adresáře, největší soubory, využití disku, volné místo, analýza místa,
  porovnání adresářů a porovnání souborů. Dialog se ovládá bez F1–F10
  (`Up`/`Down` nebo `Left`/`Right` přepínají režim, `Tab` pole, `Space`
  zaškrtává volby, `Enter` spustí, `Ctrl+S` uloží filtr, `Esc` zruší).
  Výsledky se zobrazí ve virtuálním panelu s navigací šipkami,
  `PageUp`/`PageDown`, `Home`/`End`, `Enter` odhalí umístění v aktivním
  panelu a `Esc` panel zavře. Hledání, porovnání, duplicity, analýza místa
  a velikosti adresářů běží v pracovních vláknech s výsledky přes kanál,
  takže UI zůstává responzivní. Volitelné `rg`/`fd` se zapínají v sekci
  `[search]` a výsledky se vždy znovu ověřují interním enginem. `Alt+Q`
  zobrazí textový nebo metadatový rychlý náhled aktuální položky v druhém
  panelu (`Esc` nebo druhý stisk jej zavře) – bez interního prohlížeče,
  obrázků a PDF. Uložené filtry se validují a ukládají do běžící
  konfigurace `[search]` (do souboru `config.toml` se zatím nezapisují).

Etapa 6 (vzdálené systémy) je **DONE** (2026-12-24): v knihovnách jsou
hotové FTP/FTPS, SFTP (klíč i ssh-agent), SMB/Samba, uložené profily
s klíčenkou, ověřené přenosy mezi servery v `rcommander-fs-remote` a průběh
přenosů na pozadí s workerem v `rcommander-tui`. Napojení do běžící
aplikace (E6-T08) načítá `[connections] profiles` z konfigurace a používá
`SystemProfileConnector` (`connect_profile` + `SystemKeyring`); v TUI lze
akcí `Alt+K` nebo z příkazové palety vybrat uložený profil a připojit
vzdálený backend do aktivního panelu (připojení běží v pracovním vlákně,
chyba ponechá lokální panel). Kopie do druhého panelu (`Alt+Shift+D`) a
přesun mezi různými backendy běží přes transfer worker na pozadí s průběhem,
chybovým stavem a zrušením (`Alt+Shift+X`); selhání ani zrušení nepoškodí
zdroj nebo původní cíl. Vzdálené panely odmítají lokální otevření/editor/
spuštění/náhled/hledání/archivy a operace respektují `Capabilities` backendu
(nepodporované vrátí srozumitelný důvod). Volitelné live síťové testy jsou
připravené a dokumentované, ale v prostředí bez `sshd`/`smbd`/izolované
Secret Service neběžely (viz `docs/security.md`); offline části scénáře 6
(FTP/FTPS loopback, SFTP validace/known_hosts, SMB fake seam) a TUI testy
připojení a přenosů prošly. Etapa 7 je **DONE** (2026-12-27): E7-T01 přinesla
frontu operací s typovanými stavy (`Queued -> Running -> Completed/Failed/
Cancelled`, `Paused -> Running`), kooperativní pauzou a zrušením a napojením
přenosů v TUI na frontu mimo render smyčku (ADR-052). E7-T02 přidal
uživatelské pozastavení (`Alt+Shift+S`) a pokračování (`Alt+Shift+R`)
běžícího přenosu na bezpečném checkpointu bez poškození cíle a ověření
`Capabilities::resume` pro obnovení přerušeného přenosu; nepodporovaný
backend vrátí `Unsupported` a data zůstanou nedotčená (ADR-053). E7-T03
zavedl řízené paralelní kopírování podle `transfers.concurrency` (ADR-054),
E7-T04 interní ověření integrity kopie bez SHA-256 (ADR-055) a E7-T05
jednosměrnou synchronizaci adresářů `Alt+Y` s plánem přesných cest, dvoufázovým
potvrzením trvalého mazání a prováděním na pozadí přes ověřený staging
(ADR-056); obousměrná synchronizace 191 není dostupná. E7-T06 přidal
typovaný log operací se sanitizací tajných údajů a obsahu souborů a vynucený
read-only režim napříč backendy, archivy, akcemi aplikace i UI včetně
varování, že externí shell mimo aplikaci nelze omezit (ADR-057). E7-T07
ověřil scénář 9 (plán → dvoufázové potvrzení trvalého mazání → provedení na
pozadí), přerušení přenosu ve frontě se zachováním původního cíle a
responzivitu UI během blokovaného I/O; dokumentace popisuje stavy fronty,
synchronizační plán, read-only hranice a známá omezení (ADR-058).

Etapa 8 je **DONE** (2026-12-28): E8-T01 přinesla vlastní akce jako
program + argumenty bez shellu (`[custom_actions]`), vlastní položky
akční/kontextové palety a kontextové nabídky (`[context_menus]`) se
zachováním výchozích položek a explicitní asociace souborů
(`[associations]`) s předností před výchozím `gio open`; přesné cesty
včetně mezer, metaznaků a non-UTF8 bajtů se předávají jako argumenty a
read-only/vzdálené panely vlastní akce odmítnou (ADR-059). E8-T02 přidala
integrovaný příkazový řádek na spodním stavovém řádku (`Alt+Shift+L`,
paleta i konfigurovatelná vazba `command_line`): `Esc`/`Ctrl+C` vstup
zruší bez spuštění, šipky procházejí samostatnou historií příkazů,
`Tab` doplňuje cesty včetně non-UTF8 bajtů a normální příkaz se vždy
spouští jako program + argumenty bez shellu; explicitní shell je jen
vědomý příkaz začínající `!`. V read-only režimu se příkazy odmítnou
s varováním `READ-ONLY · external shells unrestricted`, běh řídí
event loop s uvolněním/obnovením terminálu a logem `CommandLine`/`Shell`
(ADR-060). E8-T03 přidává nakonfigurované akce pro výchozí shell, Bash, Zsh
a terminál v adresáři aktivního panelu (ADR-061); povinné kontroly na Ubuntu
prošly. E8-T04 přidává akci pro spuštění příkazu s označenými soubory jako
samostatnými argumenty, E8-T05 zobrazuje asynchronní Git status aktivního
lokálního adresáře. E8-T04–T08 mají dokončené společné povinné kontroly.
E8-T06 přidává jednorázové sudo pouze pro chmod/chown po odmítnutí lokálního
backendu; ostatní operace se neeskalují. E8-T07 ukládá a obnovuje poslední
dvojici cest panelů. E8-T08 dokončila akceptační a regresní kontrolu etapy 8;
funkce 178/179 zůstávají zakázané. Všechny povinné workspace kontroly
prošly; podrobnosti a ignorované live testy jsou v `TASKS.md` a
`docs/security.md`.

Etapa 9 (stabilizace, Unicode/non-UTF8 audit, výkonové měření a finální
akceptační scénáře) ještě není dokončená. Také nejsou dokončeny E2-T11
(kopírování do schránky: chybí OSC 52 a testy, používá se `wl-copy`/`xclip`
a chyba se tiše ignoruje) a E2-T12 (Undo běžného přejmenování/kopie:
`Action::Undo` obsluhuje jen dávku hromadného přejmenování; `Journal::undo`
je pro běžné operace jen stub). Ukládání změn z konfiguračního dialogu a
uložených filtrů do souboru také zůstává mimo hotový rozsah.
Podrobný přehled je v `TASKS.md` a `PROGRESS.md`.
Při piping výstupu se TUI vůbec nespustí a binárka vypíše oznámení bez escape
sekvencí.

Co v projektu existuje:

- Rust workspace s vrstvami podle `SPEC.md` (jádro, backendy, archivy,
  přejmenování, hledání, konfigurace, TUI, aplikace);
- typované chyby v `rcommander-core` (`thiserror`) s testy;
- konfigurace v `rcommander-config` (funkce 147, 148, 150–154, 156, 157,
  159–161, 162) s testy, včetně keymapy, validace vlastních akcí/menu/
  asociací a detekce konfliktů;
- TUI v `rcommander-tui` (funkce 001–010, 012–013, 015–016, 020, 022–027,
  030, 032–036, 041–044, 046, 049, 051–057, 059–065, 070–075, 080–089,
  140–142, 145, 159–161, 164–168, 180–181, 192–194, 090–093, 095–096, 099–103,
  105–107, 108–110, 113, 120–124, 125–126, 128–129, 184–190, 197–198,
  047; schránka 037, 038, 040 je
  jen částečná — 039 je zakázaná) s testy vykreslení přes `TestBackend`
  a korektním obnovením terminálu; součástí je dialog vzdálených profilů,
  asynchronní připojení backendu, přenosy na pozadí s průběhem/zrušením
  a fronta operací s typovanými stavy a stavovým řádkem;
- archivy v `rcommander-archive` (funkce 090–093, 095–096, 099–103,
  105–107): ZIP, TAR, TAR.GZ, TAR.XZ, 7z a RAR (RAR jen čtení/extrakce),
  detekce podle magic bytes, bezpečná extrakce, tvorba, přebalení, integrita,
  hesla u podporovaných formátů, limity a read-only odmítnutí zápisů;
  v TUI `Enter` otevře read-only virtuální panel archivu, extrakce/tvorba/
  přidání/integrita jsou v keymapě i paletě a běží na pozadí;
- vzdálené backendy v `rcommander-fs-remote` a jejich napojení v TUI:
  FTP/FTPS (funkce 108, 109), SFTP s ověřením SSH host key, klíčem
  i ssh-agentem (funkce 110, 112, 121, 122), SMB/Samba (funkce 113, čistě
  Rust `smb2`, jen pojmenované účty, podepisování, bezpečný zápis přes
  dočasný soubor), profily připojení a klíčenka Secret Service (funkce 120,
  123), ověřený přenos mezi servery (funkce 124) a průběh přenosů na pozadí
  ve workeru (funkce 128, 129). Profily se načítají z `[connections]`,
  připojení a přenosy spouští TUI z akcí/palety (viz `docs/keybindings.md`).
  Známá omezení: jen explicitní FTPS, SFTP/SMB bez atomického rename,
  chmod/chown/symlinků a resume, průběh po souborech (ne bajtových blocích;
  `streaming = true` označuje proudové metody uvnitř backendů,
  `FileBackend::read_file`/`write_file` a server-to-server přenos jsou
  celosouborové); fronta přenosů s pořadím a stavy je hotová v E7-T01,
  uživatelská pauza/resume (125, 126, 185, 186) v E7-T02, limit souběžnosti
  (187) v E7-T03, ověření integrity (188) v E7-T04 a jednosměrná
  synchronizace adresářů (047, 189, 190) v E7-T05; skutečný backendový
  resume zůstává `false` (vrátí `Unsupported` bez změny dat); log operací
  bez tajných údajů a vynucený read-only režim s varováním pro externí shell
  přinesl E7-T06 a akceptační scénář 9, přerušení přenosu a responzivitu
  fronty ověřil E7-T07 (ADR-057, ADR-058);
- minimální CLI s logováním do stderr přes `tracing` (`RUST_LOG`);
- testovací fixtures v `tests/fixtures/` a integrační testy binárky;
- dokumentace: `docs/architecture.md`, `docs/decisions.md`,
  `docs/keybindings.md`, `docs/security.md`, `TASKS.md`, `PROGRESS.md`,
  `config.example.toml` (včetně vlastních akcí, kontextových nabídek
  a asociací z E8-T01 a vazby `command_line` z E8-T02);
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

### Instalace samostatné release binárky

Z kořene repozitáře sestav release binárku a nainstaluj ji do uživatelského
`~/.local/bin`:

```bash
cargo build --release
mkdir -p "$HOME/.local/bin"
install -m 755 target/release/rcommander "$HOME/.local/bin/rcommander"
```

Pokud `~/.local/bin` není v `PATH`, přidej jej do konfigurace svého shellu
nebo spouštěj `~/.local/bin/rcommander` celou cestou. Volitelný příklad
konfigurace lze zkopírovat jen při prvním nastavení; existující konfiguraci
nepřepisuj:

```bash
config_dir="${XDG_CONFIG_HOME:-$HOME/.config}/rcommander"
case "${XDG_CONFIG_HOME:-$HOME/.config}" in
  /*) ;;
  *) config_dir="$HOME/.config/rcommander" ;;
esac
mkdir -p "$config_dir"
if [ ! -e "$config_dir/config.toml" ]; then
  install -m 600 config.example.toml "$config_dir/config.toml"
fi
```

Projekt nevytváří DEB balíček. Release binárku lze také spustit přímo z
`target/release/rcommander` bez kopírování.

## Testy

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release
```

Výchozí workspace testy běží offline a nepoužívají skutečné uživatelské
adresáře; mutující testy pracují v `tempfile` adresáři.
Výjimkou
jsou volitelné síťové integrační testy FTP/FTPS, SFTP (klíč i agent) a SMB
a skutečný keyring roundtrip, které jsou ve výchozím stavu `#[ignore]`
(celkem 7 ignorovaných: 2 FTP, 2 SFTP, 1 SMB a 2 klíčenka, z toho jeden je
pomocný child test) a spouštějí se jen proti izolovanému lokálnímu serveru
podle proměnných prostředí a příkazů popsaných v `docs/security.md`.
Akceptační scénář 9 a přerušení přenosu ve frontě se zachováním cíle a
responzivitou UI ověřují testy v `crates/tui/tests/acceptance.rs`.
Offline protějšky používají vestavěný loopback FTP/FTPS server a fake-seam
SMB/SFTP testy. Testy přesunu mezi souborovými systémy používají
`/dev/shm` jen tehdy, je-li to samostatný souborový systém, jinak se
přeskočí. Archivní testy 7z/RAR vyžadují nainstalované `7z`/`unrar`; pokud
nástroj chybí, test se přeskočí s výpisem a offline testy chybějící program
ověřují vždy. Fixtures archivů jsou v `tests/fixtures/archives/` včetně
`README.md`. Vykreslení TUI se testuje přes `ratatui::backend::TestBackend`,
bez skutečného terminálu.

## Konfigurace

Cílové umístění je `${XDG_CONFIG_HOME:-~/.config}/rcommander/config.toml`;
poslední pracovní dvojice panelů (funkce 195–196) se po ukončení uloží do
sousedního `session.toml` a při dalším startu obnoví. Cesty se ukládají přesně
jako bajty; chybějící adresář se nahradí aktuálním adresářem a TUI zobrazí
oznámení. Soubor relace má oprávnění `0600`.
Komentovaný příklad je [`config.example.toml`](config.example.toml). Nové vazby
`batch_rename` (`Ctrl+Shift+R`), `undo` (`Ctrl+Z`), `command_line`
(`Alt+Shift+L`) a archivní akce
`extract_archive` (`Ctrl+Shift+E`), `create_archive` (`Ctrl+Shift+A`),
`add_to_archive` (`Alt+Shift+A`), `test_archive` (`Alt+Shift+T`) a přenosové
akce `pause_transfer` (`Alt+Shift+S`), `resume_transfer` (`Alt+Shift+R`) a
`synchronize_directories` (`Alt+Y`) jsou v příkladu uvedené.
`general.read_only = true` zapíná režim pouze pro čtení (blokuje všechny
zápisy aplikace včetně archivů, synchronizace, přenosů, editoru, spuštění
a vlastních akcí; systémové otevření přes GIO a čtení zůstávají dostupné
a stavový řádek varuje, že externí shell mimo aplikaci nelze omezit).

Vlastní akce (funkce 159–161, E8-T01) se definují v `[[custom_actions.entries]]`
jako `id`, `label`, `program` a `args`; `{path}` je volitelný a smí se
v argumentech objevit nejvýše jednou (nikdy v programu). Program se vždy
spouští jako program + argumenty bez shellu, takže mezery, metaznaky ani
non-UTF8 bajty cesty zůstanou literálním argumentem. `[[context_menus.entries]]`
připojí akci podle `action` ke kontextu `entry`, `file`, `directory` nebo
`panel` za vestavěné položky, takže výchozí ovládání zůstává dostupné;
vlastní akce se objeví i v příkazové paletě. `[[associations.entries]]`
výslovně přepíše výchozí asociaci pro zadanou příponu (`extension` bez
tečky, `action`); bez záznamu zůstává výchozí systémové MIME otevření
`gio open` (a stávající chování archivů). Příklady a prázdné výchozí
sekce jsou v [`config.example.toml`](config.example.toml).

Integrovaný příkazový řádek (funkce 165–168, E8-T02) se otevře výchozí
zkratkou `Alt+Shift+L` nebo z palety a zobrazí se na spodním stavovém
řádku. `Esc` a `Ctrl+C` během editace vstup zruší bez spuštění (mimo
editaci `Ctrl+C` dál okamžitě ukončuje aplikaci); `Up`/`Down` procházejí
historii příkazů oddělenou od historie adresářů, `Tab` doplňuje cestu
v aktuálním lokálním adresáři včetně mezer, metaznaků a non-UTF8 bajtů.
Běžný příkaz se parsuje na program a literální argumenty a spouští se bez
shellu (`std::process::Command`); znaky jako `*`, `$HOME`, `;` nebo `|`
nemají v normálním příkazu shellový význam. Explicitní shell je pouze
vědomý příkaz začínající `!` (např. `!echo hi`), který se předá jako
jediný skript `sh -c`. Pracovní adresář je aktuální adresář aktivního
lokálního panelu; vzdálené panely příkazový řádek odmítnou. V read-only
režimu se příkazy odmítnou s varováním
`READ-ONLY · external shells unrestricted` a výsledek se loguje bez obsahu
souborů či tajných údajů.

Schéma je implementované v `crates/config` (etapa 1, úkoly E1-T01–E1-T03)
včetně výchozích hodnot, validace a keymap: neznámé klíče jsou odmítnuty
s názvem pole a neplatné hodnoty vypíšou povolené varianty. Binárka načítá
`config.toml` z XDG cesty při startu; chybějící soubor znamená výchozí
hodnoty a chybný obsah se ohlásí na stderr bez pádu. Sekce `[favorites]`
definuje oblíbené adresáře s absolutními cestami (funkce 013). Akce
`Reload configuration` z palety nebo `Alt+Shift+U` znovu načte a ověří
konfiguraci za běhu; při chybě ponechá poslední platnou. Soubor se automaticky
nesleduje. Dialog konfigurace (`Alt+C`, funkce 164) mění jen běžící relaci a
`config.toml` nikdy nezapisuje.

## Dokumentace

- [`SPEC.md`](SPEC.md) — schválený rozsah funkcí a etap;
- [`docs/architecture.md`](docs/architecture.md) — vrstvy, rozhraní a chování
  hledání/náhledů;
- [`docs/decisions.md`](docs/decisions.md) — technická rozhodnutí;
- [`docs/keybindings.md`](docs/keybindings.md) — výchozí klávesy a dialogy;
- [`docs/security.md`](docs/security.md) — bezpečnost externích programů,
  archivů a vzdálených backendů;
- [`docs/final-linux-check.md`](docs/final-linux-check.md) — příkazy
  závěrečného Ubuntu testu a kontrola release CLI;
- [`TASKS.md`](TASKS.md) — etapy, úkoly a stav;
- [`PROGRESS.md`](PROGRESS.md) — aktuální stav a výsledky testů.

## Mimo rozsah

Projekt záměrně neobsahuje interní editor ani prohlížeč, PDF/obrázkové náhledy,
strom adresářů, více záložek, koš, DEB balíček, vlastní barevná témata ani Nerd
Fonts ikony. Podrobný seznam je v `SPEC.md` (položky označené **N**).
