# SPEC.md — Moderní dvoupanelový správce souborů pro Linux

**Stav:** schválený rozsah funkcí k implementaci, návrh technického řešení a etap.  
**Jazyk projektu:** Rust. **Primární systém:** Ubuntu/Linux. **Distribuce:** samostatná binárka; žádný DEB balíček.  
**Princip:** zachovat praktický dvoupanelový pracovní postup Midnight Commanderu (MC), nikoliv kopírovat celý MC.

## 1. Instrukce pro AI vývojového agenta

1. Tento dokument je zdroj pravdy. Implementuj pouze položky označené **IMPLEMENTOVAT**; položky **NEIMPLEMENTOVAT** jsou výslovně mimo rozsah.
2. Pracuj po etapách v pořadí kapitoly 8. Po každé etapě dodej funkční spustitelný program, testy, krátký changelog a seznam případných omezení. Nepřeskakuj nehotové testy.
3. Nezaváděj funkce „pro jistotu“, nové závislosti ani vlastní framework bez konkrétního důvodu. Pro nejasnosti zvol nejjednodušší bezpečné chování a zaznamenej rozhodnutí do `docs/decisions.md`.
4. Udržuj čisté oddělení jádra, backendů, TUI, konfigurace a externích integrací. Nezávislé jádro testuj bez terminálu a bez sítě.
5. Nepředstírej dokončení. Funkce je hotová, až když projdou její akceptační testy.
6. Zachovej stabilní identifikátory funkcí 001–202. Nevytvářej nové uživatelské funkce bez schválení.

## 2. Cílové chování

- Dva panely, navigace šipkami, Enter pro vstup do adresáře, Tab pro přepnutí panelu, Space pro označení položky, podporovaná myš.
- Výchozí klávesy nesmějí záviset na F1–F10, protože je Ubuntu a terminály často zachytávají. Výchozí akce musí být dostupné přes jednoduchou **příkazovou paletu** otevřenou `Ctrl+P` a volitelné přiřazené klávesy. Při kolizi nebo nedoručitelné kombinaci nabídni alternativu. Profil `mc` může F-klávesy používat dobrovolně.
- Příkazová paleta má fuzzy hledání akcí podle názvu a ukazuje aktuální zkratku. Klávesa `Esc` zavírá dialog. Pro základní operace nesmí být nutná myš.
- Enter na běžném souboru spouští výchozí aplikaci systému přes GIO (`gio open`) s bezpečným předáním argumentů bez shellové interpolace; PDF, obrázky, videa, kancelářské dokumenty a TXT se otevírají stejně jako v Nautilu. Enter na podporovaném archivu prochází jeho obsah. Enter na spustitelném souboru jej **nespouští automaticky**; explicitní akce Spustit je oddělená.
- Interní editor, interní prohlížeč, PDF a obrázkové náhledy se neimplementují. Externí editor je nastavitelný pro explicitní akci Upravit.
- Barvy vycházejí z barev terminálu; neimplementuj vlastní skin/theme engine. Barevné zvýraznění typů souborů může používat základní ANSI barvy s rozumným chováním při NO_COLOR.
- Konfigurace: jeden hlavní TOML soubor v `${XDG_CONFIG_HOME:-~/.config}/rcommander/config.toml`, rozumné výchozí hodnoty, komentovaný příklad, validace a diagnostika chybných voleb. Název `rcommander` je pracovní.
- Kopírování a přesouvání funguje lokálně i na podporovaných vzdálených backendech. Operace jsou neblokující pro UI, s průběhem a chybovými stavy. U přesunu mezi backends nejprve ověř dokončení kopie, teprve poté odstraň zdroj.

## 3. Funkční katalog (stabilní čísla)

Legenda: **I** = implementovat; **N** = neimplementovat. U N je původní název přeškrtnutý. Čísla nikdy nepřečíslovávat.

### 3.1 Rozhraní

| ID | Stav | Funkce |
|---|---|---|
| 001 | I | Dvoupanelové rozhraní |
| 002 | I | Přepínání panelů Tab |
| 003 | I | Konfigurovatelné ovládání bez závislosti na F1–F10 |
| 004 | I | Podpora myši |
| 005 | I | Spodní příkazový řádek |
| 006 | I | Skryté soubory |
| 007 | I | Řazení název/velikost/datum/přípona |
| 008 | I | Vlastní sloupce panelů |
| 009 | I | Rychlé filtrování |
| 010 | I | Barevné zvýraznění typů souborů |
| 011 | N | ~~Samostatná barevná témata~~ — **Neimplementovat** |
| 012 | I | Historie adresářů |
| 013 | I | Oblíbené adresáře |
| 014 | N | ~~Strom adresářů~~ — **Neimplementovat** |
| 015 | I | Rychlý náhled v druhém panelu: pouze textový/metadatový výpis podle podporovaných typů; bez interního prohlížeče a bez náhledu obrázků/PDF |
| 016 | I | Informace o souboru |
| 017 | N | ~~Automatické aktualizace panelů~~ — **Neimplementovat** |
| 018 | N | ~~Více záložek~~ — **Neimplementovat** |
| 019 | N | ~~Přizpůsobitelná spodní lišta~~ — **Neimplementovat** |
| 020 | I | Kontextová nabídka myší |
| 021 | N | ~~Nerd Fonts ikony~~ — **Neimplementovat** |
| 022 | I | Barvy odvozené od terminálu |

### 3.2 Operace se soubory

| ID | Stav | Funkce |
|---|---|---|
| 023 | I | Kopírování souborů/adresářů |
| 024 | I | Přesouvání souborů/adresářů |
| 025 | I | Přejmenování |
| 026 | I | Vytvoření adresáře |
| 027 | I | Vytvoření prázdného souboru |
| 028 | N | ~~Soubor ze šablony~~ — **Neimplementovat** |
| 029 | N | ~~Vytvoření celé adresářové struktury~~ — **Neimplementovat** |
| 030 | I | Mazání |
| 031 | N | ~~Přesun do koše~~ — **Neimplementovat** |
| 032 | I | Trvalé odstranění |
| 033 | I | Vícenásobný výběr |
| 034 | I | Výběr podle masky |
| 035 | I | Inverze výběru |
| 036 | I | Výběr podle regexu |
| 037 | I | Kopírovat název |
| 038 | I | Kopírovat absolutní cestu |
| 039 | N | ~~Kopírovat relativní cestu~~ — **Neimplementovat** |
| 040 | I | Kopírovat názvy označených souborů |
| 041 | I | Symbolické odkazy |
| 042 | I | Pevné odkazy |
| 043 | I | chmod |
| 044 | I | chown |
| 045 | N | ~~Změna časových značek~~ — **Neimplementovat** |
| 046 | I | Porovnání adresářů |
| 047 | I | Synchronizace adresářů |
| 048 | N | ~~Samostatný výpočet SHA-256~~ — **Neimplementovat** |
| 049 | I | Bezpečné přepsání existujících souborů |
| 050 | I | Undo poslední vratné operace; nevratné mazání nemá Undo |

### 3.3 Chytré hromadné přejmenování

| ID | Stav | Funkce |
|---|---|---|
| 051 | I | Hromadné přejmenování |
| 052 | I | Náhled starý → nový název před potvrzením |
| 053 | I | Číslování, volba začátku a šířky |
| 054 | I | Prefix |
| 055 | I | Suffix |
| 056 | I | Nahrazení podřetězce |
| 057 | I | Odstranění podřetězce |
| 058 | N | ~~Regex v přejmenování~~ — **Neimplementovat** |
| 059 | I | Malá písmena |
| 060 | I | Velká písmena |
| 061 | I | Odstranění diakritiky |
| 062 | I | Mezery → pomlčky |
| 063 | I | Odstranění nežádoucích znaků |
| 064 | I | Změna přípony |
| 065 | I | Datum v názvu (čas změny souboru, explicitní formát) |
| 066 | N | ~~EXIF přejmenování~~ — **Neimplementovat** |
| 067 | N | ~~ID3 přejmenování~~ — **Neimplementovat** |
| 068 | N | ~~Metadata PDF pro přejmenování~~ — **Neimplementovat** |
| 069 | N | ~~Ukládání pravidel jako šablon~~ — **Neimplementovat** |
| 070 | I | Řetězení více pravidel v daném pořadí |
| 071 | I | Undo hromadného přejmenování |
| 072 | I | Detekce kolizí, duplicit a nepovolených názvů |

### 3.4 Vyhledávání

| ID | Stav | Funkce |
|---|---|---|
| 073 | I | Rychlé hledání v panelu |
| 074 | I | Rekurzivní hledání |
| 075 | I | Podle názvu |
| 076 | I | Podle masky |
| 077 | I | Podle obsahu |
| 078 | I | Regex ve vyhledávání |
| 079 | I | Podle velikosti |
| 080 | I | Podle data |
| 081 | I | Podle přípony |
| 082 | I | Duplicity |
| 083 | I | Prázdné adresáře |
| 084 | I | Největší soubory |
| 085 | N | ~~Podobné názvy~~ — **Neimplementovat** |
| 086 | I | Uložení vyhledávacího filtru |
| 087 | I | Výsledky ve virtuálním panelu |
| 088 | I | Volitelná integrace ripgrep |
| 089 | I | Volitelná integrace fd |

### 3.5 Archivy

| ID | Stav | Funkce |
|---|---|---|
| 090 | I | Procházení ZIP |
| 091 | I | Procházení TAR |
| 092 | I | TAR.GZ |
| 093 | I | TAR.XZ |
| 094 | N | ~~TAR.ZST~~ — **Neimplementovat** |
| 095 | I | 7z |
| 096 | I | RAR (čtení a extrakce, ne tvorba) |
| 097 | N | ~~Prohlížení DEB~~ — **Neimplementovat** |
| 098 | N | ~~Prohlížení RPM~~ — **Neimplementovat** |
| 099 | I | Vytváření ZIP |
| 100 | I | Vytváření TAR.GZ |
| 101 | I | Vytváření 7z |
| 102 | I | Rozbalení vybraných souborů |
| 103 | I | Přidání do podporovaných zapisovatelných archivů bezpečným přebalením |
| 104 | N | ~~Mazání z archivů~~ — **Neimplementovat** |
| 105 | I | Test integrity archivu |
| 106 | I | Heslem chráněné archivy, pokud formát/backend podporuje |
| 107 | I | Detekce formátu podle obsahu, nejen přípony |

### 3.6 Vzdálené systémy

| ID | Stav | Funkce |
|---|---|---|
| 108 | I | FTP |
| 109 | I | FTPS |
| 110 | I | SFTP |
| 111 | N | ~~SCP~~ — **Neimplementovat** |
| 112 | I | SSH připojení pro SFTP; nikoli samostatný terminálový SSH klient |
| 113 | I | SMB/Samba |
| 114 | N | ~~WebDAV~~ — **Neimplementovat** |
| 115 | N | ~~Amazon S3~~ — **Neimplementovat** |
| 116 | N | ~~S3 kompatibilní úložiště~~ — **Neimplementovat** |
| 117 | N | ~~Google Drive~~ — **Neimplementovat** |
| 118 | N | ~~OneDrive~~ — **Neimplementovat** |
| 119 | N | ~~rclone~~ — **Neimplementovat** |
| 120 | I | Uložené profily připojení |
| 121 | I | SSH klíče |
| 122 | I | SSH agent |
| 123 | I | Hesla bezpečně přes systémovou klíčenku; nikdy plaintext v TOML |
| 124 | I | Přenos mezi servery přes bezpečný stream nebo dočasný soubor |
| 125 | I | Fronta přenosů |
| 126 | I | Obnovení přenosu, pokud to backend bezpečně podporuje |
| 127 | N | ~~Limit rychlosti~~ — **Neimplementovat** |
| 128 | I | Průběh přenosu |
| 129 | I | Přenos na pozadí |

### 3.7 Otevírání, externí editor a náhledy

| ID | Stav | Funkce |
|---|---|---|
| 130 | N | ~~Interní textový prohlížeč~~ — **Neimplementovat** |
| 131 | N | ~~Interní textový editor~~ — **Neimplementovat** |
| 132 | I | Konfigurovatelný externí editor |
| 133 | N | ~~Speciální VS Code integrace~~ — **Neimplementovat** |
| 134 | N | ~~Speciální Micro integrace~~ — **Neimplementovat** |
| 135 | N | ~~Zvýraznění syntaxe v interním editoru~~ — **Neimplementovat** |
| 136 | N | ~~Hledání v interním prohlížeči~~ — **Neimplementovat** |
| 137 | N | ~~Nahrazování v interním editoru~~ — **Neimplementovat** |
| 138 | N | ~~Hex prohlížeč~~ — **Neimplementovat** |
| 139 | N | ~~Hex editor~~ — **Neimplementovat** |
| 140 | I | Porovnání dvou souborů (obsah, externí diff nebo jednoduchý výstup) |
| 141 | I | Textový náhled Markdown v panelu, bez renderování dokumentu |
| 142 | I | Textový náhled JSON v panelu |
| 143 | N | ~~Obrázkové náhledy~~ — **Neimplementovat** |
| 144 | N | ~~PDF náhledy~~ — **Neimplementovat** |
| 145 | I | Detekce kódování pro podporované textové náhledy |
| 146 | N | ~~Převod kódování~~ — **Neimplementovat** |
| 202 | I | Enter na souboru otevře výchozí systémovou aplikaci (GIO/MIME) |

### 3.8 Konfigurace

| ID | Stav | Funkce |
|---|---|---|
| 147 | I | Jeden hlavní konfigurační soubor |
| 148 | I | TOML |
| 149 | N | ~~Alternativní JSON konfigurace~~ — **Neimplementovat** |
| 150 | I | Kompletní mapování kláves |
| 151 | I | Více profilů kláves |
| 152 | I | Volitelný MC profil |
| 153 | I | Vlastní klávesové kombinace |
| 154 | I | Kontrola konfliktů kláves |
| 155 | N | ~~Konfigurace barevných témat~~ — **Neimplementovat** |
| 156 | I | Konfigurace panelů |
| 157 | I | Konfigurace externího editoru |
| 158 | N | ~~Konfigurace příkazů~~ — **Neimplementovat** |
| 159 | I | Vlastní akce |
| 160 | I | Vlastní kontextové nabídky |
| 161 | I | Asociace souborů, s předností systémového MIME výchozího nastavení, pokud není výslovně přepsáno |
| 162 | I | Načítání změn TOML za běhu (pouze konfigurace, nikoliv refresh panelů) |
| 163 | N | ~~Import/export nastavení~~ — **Neimplementovat** |
| 164 | I | TUI dialog konfigurace |

### 3.9 Shell a Linux

| ID | Stav | Funkce |
|---|---|---|
| 165 | I | Integrovaný příkazový řádek |
| 166 | I | Spouštění systémových příkazů |
| 167 | I | Historie příkazů |
| 168 | I | Doplňování cest |
| 169 | I | Přepnutí do shellu |
| 170 | I | Bash |
| 171 | I | Zsh |
| 172 | N | ~~Fish integrace~~ — **Neimplementovat** |
| 173 | I | Otevřít terminál v adresáři |
| 174 | I | Spouštění skriptů |
| 175 | I | Předat výběr skriptu |
| 176 | I | Příkaz nad více soubory |
| 177 | I | Git status v panelu |
| 178 | N | ~~Git diff~~ — **Neimplementovat** |
| 179 | N | ~~Git commit/push/pull~~ — **Neimplementovat** |
| 180 | I | Využití disku |
| 181 | I | Volné místo |
| 182 | I | Práce s právy root, je-li aplikace takto explicitně spuštěna |
| 183 | I | Jednotlivé privilegované operace přes explicitní sudo/polkit postup; nikdy tichá eskalace |

### 3.10 Pokročilé operace

| ID | Stav | Funkce |
|---|---|---|
| 184 | I | Fronta operací |
| 185 | I | Pozastavit kopírování |
| 186 | I | Pokračovat v kopírování |
| 187 | I | Paralelní kopírování s omezenou souběžností |
| 188 | I | Ověření integrity po kopírování (interní kontrola, bez samostatného nástroje SHA-256) |
| 189 | I | Synchronizace dvou adresářů |
| 190 | I | Jednosměrná synchronizace |
| 191 | N | ~~Obousměrná synchronizace~~ — **Neimplementovat** |
| 192 | I | Duplicity |
| 193 | I | Velikosti adresářů na pozadí |
| 194 | I | Analýza obsazení místa |
| 195 | I | Záložky pracovních relací (uložené dvojice cest, nikoli UI taby) |
| 196 | I | Obnovení poslední relace |
| 197 | I | Log operací bez hesel a citlivých údajů |
| 198 | I | Režim pouze pro čtení |
| 199 | I | Unicode |
| 200 | I | Dlouhé cesty |
| 201 | I | Plynulý chod s desítkami tisíc souborů |

## 4. Návrh architektury

Rust workspace:

- `crates/core`: doménové typy, operace, plánovač úloh, výsledky, chyby, bezpečnostní validace.
- `crates/fs-local`: lokální soubory, metadata, odkazy a oprávnění.
- `crates/fs-remote`: FTP/FTPS, SFTP, SMB adaptéry.
- `crates/archive`: virtuální read-only strom archivu a explicitní zapisovací operace.
- `crates/rename`: čistý transformační engine s preview a transakčním plánem.
- `crates/search`: lokální vyhledávání, filtry, duplicity.
- `crates/config`: TOML, keymap, validace, reload.
- `crates/tui`: Ratatui/Crossterm, panely, dialogy, paleta.
- `crates/app`: CLI entry point a orchestrace.

`FileBackend` musí poskytovat jednotné operace `list/stat/read/write/create_dir/rename/remove` s deklarovanými schopnostmi. Nepředpokládej, že vzdálený backend umí atomický rename, chmod, symlinky nebo resume. Zapisovací operace používej jen tam, kde je backend bezpečně podporuje; UI musí uvést důvod nedostupnosti.

Doporučené knihovny k prověření před implementací: `ratatui`, `crossterm`, `tokio`, `serde`, `toml`, `tracing`, `thiserror`, `tempfile`, `unicode-normalization`. Pro síť a archivy vyber aktuálně udržované knihovny až po ověření jejich schopností, licencí a bezpečnostních vlastností. Nevybírej knihovnu pouze podle názvu.

## 5. Klávesy a konfigurace

Závazné výchozí minimum:

| Klávesa | Akce |
|---|---|
| Tab | Přepnout aktivní panel |
| Šipky / PageUp / PageDown / Home / End | Navigace |
| Enter | Adresář → vstoupit; archiv → procházet; běžný soubor → systémově otevřít |
| Backspace | Nadřazený adresář (pokud není aktivní textové pole) |
| Space | Označit/odznačit položku |
| Ctrl+P | Příkazová paleta |
| Esc | Zavřít dialog / zrušit rozpracovanou volbu |

Ostatní operace musí být dostupné z palety a přes uživatelské mapování. Navrhni dodatečné nekolidující klávesy až po testech v Ubuntu GNOME Terminal, tmux a přes SSH; žádná funkce nesmí záviset na jediné klávese, kterou terminál může zachytit.

Příklad TOML (konkrétní schéma stabilizuj v etapě 1):

```toml
[general]
show_hidden = true
confirm_delete = true

[panels]
layout = "dual"
sort_by = "name"

[keybindings]
profile = "default"
command_palette = "Ctrl+P"
create_file = "Ctrl+N"

[external]
editor = ["nano", "{path}"]

[transfers]
concurrency = 2
```

Vlastní příkazy ukládej jako program + pole argumentů, nikoliv jako implicitní `sh -c`. Explicitní shellové příkazy jsou dovoleny pouze jako vědomá uživatelská akce. Neumožni nahrazení `{path}` shellovým řetězcem bez escapování.

## 6. Bezpečnost a konzistence

- Mazání je **trvalé**, protože koš je vyřazen. Vždy potvrdit počet položek a cíl; rekurzivní mazání zvýraznit. Nikdy neodstraňovat cílový soubor před úspěšným zápisem náhrady.
- Kopírování: pokud to backend umožňuje, zapisovat do dočasného souboru ve stejné cílové složce, poté atomicky přejmenovat. Při chybě zachovat původní soubor a nabídnout vyčištění dočasných dat.
- Přejmenování více souborů: připravit plán, zkontrolovat kolize (včetně cyklů A→B, B→A), zobrazit preview, provést bezpečnou sekvenci přes dočasné názvy a uchovat undo journal. Pokud některý krok selže, nabídnout obnovu a přesně vypsat stav.
- Archivy: blokovat path traversal (`../`, absolutní cesty), nebezpečné symlinky a dekompresní bomby; limity rozbalených dat a počtu položek musí být konfigurovatelné. Nezapisovat přímo do existujícího archivu bez bezpečné náhrady.
- Síť: ověřovat TLS certifikáty a SSH host keys, nepřijímat neznámý klíč potichu; hesla nikdy nelogovat a neukládat v plaintextu.
- Otevírání vzdáleného souboru: stáhnout do bezpečného dočasného místa a otevřít lokálně. Automatický zápis změn zpět **není** součástí otevření; vyžaduje samostatnou explicitní operaci, aby nedošlo ke ztrátě dat.
- Read-only režim musí blokovat veškeré zápisy napříč backends, archivy, shellovými akcemi aplikace a UI; pro externí shell zobraz varování, že systémové příkazy mimo aplikaci nelze vynutit jako read-only.

## 7. Akceptační scénáře

1. Na Ubuntu spustit binárku bez DEB instalace; otevřou se dva panely. `Ctrl+P` vyvolá paletu a `Tab` přepíná panel.
2. Vytvořit `novy.txt`, zkopírovat jej, přesunout, přejmenovat a s potvrzením trvale smazat; ověřit chování při odmítnutém oprávnění.
3. Enter na PDF spustí výchozí systémový PDF prohlížeč, na JPG výchozí prohlížeč obrázků, na adresáři navigaci, na ZIP procházení archivu; žádný interní PDF/obrázkový náhled.
4. Označit `Žlutá fotka 1.jpg` a `Žlutá fotka 2.jpg`; aplikovat odstranění diakritiky, mezery→pomlčky a prefix. Náhled odpovídá výsledku; kolizní názvy operaci zablokují; Undo obnoví původní názvy.
5. Otevřít ZIP/TAR/TAR.GZ/TAR.XZ/7z/RAR testovací archivy; extrahovat vybrané položky. Zkusit škodlivou cestu `../../escape`: soubor se nesmí vytvořit mimo cíl.
6. Připojit se na SFTP klíčem i přes SSH agent, FTP/FTPS a SMB testovací server; kopírovat oběma směry; přerušení přenosu nesmí poškodit původní cílový soubor.
7. Změnit TOML keymap a ověřit reload bez restartu; neplatné zkratky vyvolají srozumitelnou chybu, ne pád.
8. Otevřít adresář s 10 000 soubory; UI reaguje na vstup během načítání, kopírování a výpočtu velikostí.
9. Jednosměrná synchronizace nejprve zobrazí plán změn a nikdy bez výslovného potvrzení nemaže cíl.
10. `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` a release build projdou.

Výkonové **cíle k měření**, nikoli předem garantované výsledky: start pod 100 ms v typickém lokálním prostředí, plynulé ovládání panelu s 10 000 položkami, bez blokování UI při I/O. Měř na konkrétním stroji a výsledky zapisuj.

## 8. Etapy vývoje

| Etapa | Rozsah | Výstup / brána dokončení |
|---|---|---|
| 0. Kostra | Workspace, CI, logging, chyby, test fixtures, rozhodnutí o závislostech | Kompilovatelná binárka, fmt/clippy/test |
| 1. TUI + konfigurace | 001–010, 012–013, 016, 020, 022, 147–154, 156–157, 162, 164; paleta a klávesy | Dva panely, navigace, TOML, bez F-kláves |
| 2. Lokální soubory | 023–027, 030, 032–044, 049–050, 132, 202 | Bezpečné operace, Enter přes GIO, externí editor |
| 3. Přejmenování | 051–057, 059–065, 070–072 | Preview, kolize, Undo, testy cyklů |
| 4. Vyhledávání a metadata | 015, 036, 046, 073–084, 086–089, 140–142, 145, 180–181, 192–194 | Filtrování, vyhledávání, duplicity, textové náhledy |
| 5. Archivy | 090–093, 095–096, 099–103, 105–107 | Procházení, extrakce, tvorba, bezpečnostní testy |
| 6. Vzdálené backends | 108–110, 112–113, 120–124, 128–129 | FTP/FTPS/SFTP/SMB a bezpečné profily |
| 7. Fronty a synchronizace | 047, 125–126, 184–190, 197–198 | Pozastavení/resume, integrita, plán synchronizace |
| 8. Linux integrace | 159–161, 165–171, 173–177, 182–183, 195–196 | Shell, vlastní akce, Git status, relace, sudo |
| 9. Stabilizace | 200–201, audit, dokumentace, benchmarky, regresní testy | Release binárka, instalační instrukce bez DEB |

Položky 037–040, 041–044 a 199 jsou průřezové a mají být implementovány při nejbližší odpovídající etapě. Každá etapa musí zahrnout regresní testy všech předchozích etap.

## 9. Očekávané soubory repozitáře

- `README.md`: instalace ze samostatné binárky, klávesy, ukázky použití.
- `SPEC.md`: tento dokument.
- `docs/decisions.md`: rozhodnutí a odůvodnění.
- `docs/architecture.md`: vrstvy, rozhraní backendů, stavové přechody.
- `docs/keybindings.md`: výchozí a MC profil.
- `docs/security.md`: rizika přenosů, archivů a mazání.
- `config.example.toml`: kompletní komentovaný příklad.
- `tests/`: integrační testy s dočasnými adresáři, fixture archivy a volitelnými lokálními testovacími servery.

## 10. Definice hotového projektu

Projekt je dokončen pouze tehdy, když všechny položky I fungují, všechny N chybí z UI i implementačního rozsahu, projdou automatické testy a manuální akceptační scénáře, binárka běží na podporovaném Ubuntu a existuje přehled známých omezení. Nesmí být přidán DEB build, vlastní interní editor ani prohlížeč PDF/obrázků.
