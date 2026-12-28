# Bezpečnost

Tento dokument popisuje pravidla pro otevření souboru v systémové asociaci
(funkce 202), spuštění nakonfigurovaného externího editoru (funkce 132),
explicitní spuštění spustitelného souboru (`Run`), bezpečnost archivů a
vzdálených backendů.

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
  vynucení read-only pro všechny zápisy aplikace je hotové v E7-T06
  (ADR-057) a varování stavového řádku upozorňuje, že externí shell mimo
  aplikaci nelze omezit.

## Vzdálené systémy — FTP a FTPS

FTP a explicitní FTPS implementuje `crates/fs-remote` (funkce 108, 109).

- **Ověřování TLS:** FTPS vždy ověřuje certifikát serveru přes rustls 0.23
  (systémové a Mozilla kořeny, volitelně doplněné PEM souborem
  `ca_cert_file`). Ověření nelze vypnout; neznámý certifikát nebo
  nesouhlasící název selže jako typovaná chyba `Verification` ještě před
  odesláním `USER`/`PASS`. Podporován je jen explicitní režim (`AUTH TLS`);
  implicitní FTPS není implementován.
- **Přihlašovací údaje:** `FtpCredentials` a `FtpConfig` neimplementují
  `Serialize` a jejich `Debug` zobrazuje uživatelské jméno i heslo jako
  `<redacted>`. Knihovna `suppaftp` je zkompilovaná s `no-log`, takže její
  logování nemůže vypsat `PASS`; vlastní logy obsahují jen server, režim
  a operaci. CR/LF/NUL v údajích jsou odmítnuty a chyby údaje neobsahují.
- **Validace cest:** vzdálené cesty musí být absolutní UTF-8 bez `.`/`..`
  složek a řídicích znaků; názvy položek nesmí obsahovat `/`, být `.`/`..`,
  obsahovat řídicí znaky, NUL ani být non-UTF-8. Kontrola proběhne před
  odesláním příkazu na server.
- **Bezpečný zápis:** upload jde nejprve do dočasného souboru v cílové
  složce, ověří se velikost přes `SIZE`, pokud ji server podporuje, a teprve
  potom se instaluje přes `RNFR`/`RNTO`. Při nahrazování existujícího cíle
  se původní cíl přesune na záložní jméno a při selhání se obnoví; dočasná
  data se uklidí. Schopnosti backendu poctivě uvádějí, že `rename` není
  atomický a chmod, chown, symlinky, hardlinky ani resume nejsou podporované;
  nepodporované operace vrátí `Unsupported` s důvodem.
- **Testy:** offline unit testy používají vestavěný loopback FTP/FTPS server
  s in-memory soubory a testovacím self-signed certifikátem; žádný reálný
  server se nepoužívá. Volitelné integrační testy proti izolovanému
  lokálnímu FTP/FTPS serveru jsou v `crates/fs-remote/tests/ftp_integration.rs`
  a jsou `#[ignore]`; spouštějí se přes proměnné prostředí
  `RCOMMANDER_FTP_TEST_HOST`, `PORT`, `USER`, `PASSWORD`, `DIR` a pro FTPS
  `SERVER_NAME`, `CA_CERT` (viz komentář v souboru). Nikdy je nesměrujte na
  produkční server.

## Vzdálené systémy — SFTP, SSH klíče a agent

SFTP implementuje `crates/fs-remote/src/sftp.rs` (funkce 110, 112, 121,
122) přes `russh` 0.63 a `russh-sftp` 4.0.

- **Ověřování SSH host key:** klíč serveru se vždy ověřuje v
  `Handler::check_server_key` proti souboru `known_hosts`
  (`$HOME/.ssh/known_hosts` nebo explicitní soubor přes
  `with_known_hosts_file`). Neznámý klíč je odmítnut jako typovaná chyba
  `Verification` s SHA-256 fingerprintem; změněný klíč je odmítnut vždy
  (i při zapnutém trust-on-first-use), protože může znamenat
  man-in-the-middle útok. Host certifikáty jsou odmítnuty. Volitelný
  `with_trust_new_host_keys(true)` nový klíč uloží a zaloguje jeho fingerprint
  jako varování — nikdy tiše. Dva různé klíče stejného algoritmu pro stejný
  hostitel v `known_hosts` jsou odmítnuty.
- **Autentizace:** klíčovým souborem (`SftpAuth::KeyFile`, RSA přes
  `HashAlg::Sha256`) nebo přes ssh-agent (`SftpAuth::Agent`,
  `SSH_AUTH_SOCK`, `request_identities`). Hesla ani passphrase se neukládají;
  `SftpConfig` neimplementuje `Serialize` a jeho `Debug` rediguje uživatelské
  jméno. Chybějící klíč nebo agent je typovaná `Config`/`Authentication`
  chyba. Hostname, uživatelské jméno a další řetězce se validují proti
  CR/LF/NUL a řídicím znakům.
- **Validace cest:** vzdálené cesty musí být absolutní UTF-8 bez `.`/`..`
  složek a řídicích znaků; názvy položek procházejí stejnou validací jako u
  FTP (žádný `/`, `.`, `..`, řídicí znaky, NUL ani non-UTF-8).
- **Bezpečný zápis a poctivé schopnosti:** `write_file` zapisuje nejprve do
  dočasného souboru v cílové složce a teprve potom ho instaluje; při chybě se
  dočasná data uklidí a původní cíl zůstane nedotčený. `copy` je streamovací
  a rekurzivní, `move_entry` v rámci složky používá `rename`, mezi složkami
  nejprve kopíruje, ověří velikost a teprve potom smaže zdroj; `remove_entry`
  nemaže cíle symlinků. `Capabilities` uvádějí `atomic_rename`, `chmod`,
  `chown`, `symlink`, `hardlink`, `resume` = false a `streaming` = true;
  nepodporované operace vrací `Unsupported` s důvodem.
- **Testy:** offline unit testy (`crates/fs-remote/src/sftp/tests.rs`, 26
  testů) pokrývají validaci konfigurace, redakci `Debug`, přijetí známého
  klíče, odmítnutí neznámého/změněného klíče a dvou konkurujících klíčů,
  trust-on-first-use zápis, port `[host]:port`, mapování atributů a chyb a
  čištění textu serveru. Dva volitelné integrační testy proti izolovanému
  `sshd` jsou v `crates/fs-remote/tests/sftp_integration.rs` (klíčovým
  souborem a přes ssh-agent), jsou `#[ignore]` a konfigurují se přes
  `RCOMMANDER_SFTP_*` (viz komentář v souboru a tabulka níže). Nikdy je
  nesměrujte na produkční server.

## Vzdálené systémy — SMB/Samba

SMB backend implementuje `crates/fs-remote/src/smb.rs` (funkce 113) přes
čistě Rust knihovnu `smb2` 0.44 (SMB 2/3, NTLM, podepisování, volitelné
šifrování).

- **Přihlášení a ověření:** používají se jen pojmenované účty; prázdné
  uživatelské jméno je odmítnuto a host/anonymní session se nepoužívají.
  Knihovna pro pojmenovaný účet vždy aktivuje podepisování požadavků i
  odpovědí a nepodepsanou nebo změněnou odpověď odmítne jako
  `SignatureInvalid`; selhání ověření negotiation je `Verification`.
  Pokud server na pojmenovaný účet odpoví host nebo anonymní session
  (například Samba s `map to guest = bad user` při špatném heslu), klient
  ji odmítne jako `Authentication`. Šifrování SMB3 se použije, když ho
  server nebo share vyžaduje; vynucené šifrování není zapnuté, aby se
  backend připojil i k serverům bez SMB3 šifrování. `dfs_enabled = false`
  brání skrytému připojení a předání přihlašovacích údajů na jiný server
  podle DFS referalu.
- **Přihlašovací údaje:** `SmbCredentials` a `SmbConfig` neimplementují
  `Serialize` a jejich `Debug` zobrazuje uživatelské jméno, heslo i doménu
  jako `<redacted>`. CR/LF/NUL v údajích, prázdný nebo řídicí znaky
  obsahující host, neplatný název share, port 0 a nulový timeout se odmítnou
  před síťovým spojením. Chyby obsahují jen server, operaci a bezpečný
  důvod, nikdy přihlašovací údaje.
- **Validace cest a názvů:** vzdálené cesty musí být absolutní UTF-8 bez
  `.`/`..` složek a řídicích znaků; názvy položek procházejí stejnou
  validací jako u FTP (žádný `/`, `.`, `..`, řídicí znaky, NUL ani non-UTF-8).
  Výpis ze serveru zahazuje `.` a `..` a každý název znovu ověří.
- **Bezpečný zápis a poctivé schopnosti:** `write_file` zapisuje nejprve do
  dočasného souboru `.rcommander_tmp_<pid>_<counter>` v cílové složce a
  teprve potom ho nainstaluje přes SMB rename; při chybě se dočasná data
  uklidí a původní cíl zůstane nedotčený. `copy` je streamovací a rekurzivní
  přes dočasný strom, který se před instalací ověří; `move_entry` v rámci
  složky používá rename, mezi složkami nejprve kopíruje a ověřuje a teprve
  potom maže zdroj; `remove_entry` maže strom zdola nahoru a odkazy
  odstraňuje přes `delete_link` bez následování cíle. `Capabilities` uvádějí
  `atomic_rename`, `chmod`, `chown`, `symlink`, `hardlink`, `resume` = false
  a `streaming` = true; nepodporované operace vrací `Unsupported` s důvodem.
  Metadata neinventují POSIX práva ani uid/gid.
- **Testy:** offline unit testy (`crates/fs-remote/src/smb/tests.rs`, 37
  testů) používají in-memory fake interního seamu `SmbOps` a pokrývají
  validaci konfigurace, redakci `Debug`, mapování chyb a metadat, všechny
  `FileBackend` operace, bezpečný zápis, úklid při selhání, kopie, přesun,
  mazání bez následování odkazů a nepodporované operace. Volitelný
  integrační test proti izolovanému lokálnímu Samba serveru je v
  `crates/fs-remote/tests/smb_integration.rs`, je `#[ignore]` a konfiguruje
  se přes `RCOMMANDER_SMB_TEST_*` (viz komentář v souboru). Nikdy ho
  nesměrujte na produkční server ani reálná data.

## Vzdálené systémy — uložené profily a klíčenka

Profily připojení jsou uložené v `[connections] profiles` v
`config.toml` (funkce 120, 123). Obsahují jen necitlivé parametry připojení;
hesla a tokeny se do TOML nikdy neukládají.

- **Žádná tajemství v TOML:** schéma `ConnectionProfile` nemá pole pro
  heslo, passphrase, token ani klíč. Před deserializací se navíc rekurzivně
  kontroluje celá sekce `[connections]`; klíč obsahující `password`,
  `passphrase`, `secret`, `token`, případně `passwd`, `apikey`, `accesskey`,
  `privatekey` nebo `credentials` je odmítnut chybou s přesnou cestou pole
  (např. `connections.profiles[0].password`). Hodnota odmítnutého klíče se
  nikdy neobjeví v chybové zprávě ani logu.
- **Validace profilů:** název musí být neprázdný, bez řídicích znaků a
  jedinečný; host nesmí být prázdný ani obsahovat mezery/řídicí znaky;
  uživatelské jméno musí být neprázdné a bez řídicích znaků; port 0 je
  odmítnut (výchozí je 21 pro FTP/FTPS, 22 pro SFTP a 445 pro SMB).
  `kind = "smb"` vyžaduje platný `share` (bez `/`, `\`, `.`/`..` a řídicích
  znaků) a volitelný `domain`; `kind = "sftp"` vyžaduje `auth = "key"` s
  absolutní cestou `key_file`, nebo `auth = "agent"` bez `key_file`, a
  volitelné absolutní `known_hosts_file`; `trust_new_host_keys` je ve
  výchozím stavu vypnuté. `kind = "ftps"` přijímá `tls_server_name` a
  absolutní `ca_cert_file`; plain FTP je odmítne. Pole patřící jinému
  protokolu jsou odmítnuta s názvem pole, nikdy tiše ignorována.
- **Klíčenka:** hesla pro FTP/FTPS/SMB se ukládají a načítají pouze přes
  systémovou klíčenku Secret Service (`rcommander-fs-remote::keyring`,
  služba `rcommander`, účet = název profilu). SFTP klíčenku nepoužívá a
  autentizuje se klíčovým souborem nebo ssh-agentem. Implementace nemá
  plaintextový ani mock fallback: chybějící, zamčená nebo nedostupná služba
  vrátí typovanou `KeyringError::Unavailable` s jasným vysvětlením a
  žádným pádem. Chyby platformy se shrnou bezpečným textem, nikdy nepředávají
  surová data ani heslo.
- **Připojení z profilu:** `resolve_profile` nejprve profil zvaliduje,
  teprve potom načte heslo z klíčenky a sestaví konfiguraci backendu;
  `connect_profile` otevře síťové spojení. Chybějící heslo nebo chybějící
  služba je chyba `CoreError::Config` ještě před jakýmkoli síťovým
  požadavkem. Konfigurace backendu i `ProfileBackendConfig` redigují
  přihlašovací údaje v `Debug` a neimplementují `Serialize`; logy ani chyby
  neobsahují heslo ani uživatelské jméno.
- **Ukládání konfigurace:** `ConfigStore::save`/`save_config` zapisují TOML
  atomicky přes dočasný soubor s mode `0600`; nevalidní profil nebo citlivý
  klíč soubor nezmění.
- **Přenosy mezi servery:** `rcommander_fs_remote::transfer_entry` zapisuje
  do jedinečného dočasného jména v cílové složce, ověřuje typ, velikost,
  obsah a strukturu celého stromu včetně symlinků a existující cíl bez
  potvrzení odmítne před zápisem. Při potvrzené náhradě se původní cíl odloží
  stranou a po ověření nové cílové cesty uklidí; selhání uklidí dočasná data a
  zachová zdroj i původní cíl. Zdroj se v režimu přesunu maže až po ověření
  cíle. Chybové cesty ověřování ukazují cílovou cestu, ne interní dočasné
  jméno. Průběh přenosu se hlásí po fázích a dokončených souborech; zrušení
  z callbacku nebo workeru je kooperativní, uklidí staging a zdroj ani
  původní cíl nezmění. Chybové zprávy a průběh neobsahují přihlašovací údaje.
- **Testy:** offline testy používají fake klient `SecretStore` (ukládání,
  načtení, smazání, chybějící služba, chybějící heslo, validace před
  přístupem ke klíčence, redakce `Debug` a logů). Integrační test
  `tests/keyring_integration.rs` spouští skutečný `SystemKeyring` v
  izolovaném podprocesu s neplatnou D-Bus adresou a ověřuje srozumitelnou
  chybu bez pádu; skutečný roundtrip proti běžící klíčence je `#[ignore]` a
  vyžaduje `RCOMMANDER_KEYRING_TEST=1` a vlastní testovací profil.

## Volitelné síťové integrační testy a akceptace scénáře 6

Výchozí `cargo test --workspace` je offline a nepotřebuje žádný server.
Volitelné síťové testy jsou označené `#[ignore]` a smějí se spouštět jen
proti izolovanému lokálnímu serveru nebo jednorázovému kontejneru. Nikdy je
nesměrujte na produkční server ani na reálná uživatelská data. Všechny
testovací účty, hesla, klíče a certifikáty musí být vytvořené jen pro test;
v repozitáři žádné skutečné údaje ani síťové fixtures nejsou.

| Test | Příkaz | Proměnné prostředí | Bez prostředí |
|---|---|---|---|
| FTP + explicitní FTPS | `cargo test -p rcommander-fs-remote --test ftp_integration -- --ignored` | `RCOMMANDER_FTP_TEST_HOST` (povinné), `RCOMMANDER_FTP_TEST_PORT` (výchozí 21), `RCOMMANDER_FTP_TEST_USER` (výchozí `anonymous`), `RCOMMANDER_FTP_TEST_PASSWORD`, `RCOMMANDER_FTP_TEST_DIR` (výchozí `/`); pro FTPS `RCOMMANDER_FTP_TEST_SERVER_NAME` a `RCOMMANDER_FTP_TEST_CA_CERT` (PEM testovací CA) | test se přeskočí s výpisem, pokud chybí hostitel; při `--ignored` se pouští oba testy, takže pro server jen s plain FTP použijte filtr `plain_ftp_round_trip_against_local_server` a pro FTPS `explicit_ftps_round_trip_against_local_server` |
| SFTP klíčovým souborem | `cargo test -p rcommander-fs-remote --test sftp_integration sftp_key_round_trip -- --ignored` | `RCOMMANDER_SFTP_HOST`, `RCOMMANDER_SFTP_PORT`, `RCOMMANDER_SFTP_USER`, `RCOMMANDER_SFTP_KNOWN_HOSTS` a `RCOMMANDER_SFTP_KEY` (testovací privátní klíč) | test se přeskočí, pokud není nastavený `RCOMMANDER_SFTP_HOST` |
| SFTP přes ssh-agent | `cargo test -p rcommander-fs-remote --test sftp_integration sftp_agent_round_trip -- --ignored` | stejné `RCOMMANDER_SFTP_*` bez `KEY` + `SSH_AUTH_SOCK` s načteným testovacím klíčem (např. `eval "$(ssh-agent -s)" && ssh-add /tmp/rcommander_test_key`) | test se přeskočí bez hostitele nebo bez `SSH_AUTH_SOCK` |
| SMB/Samba | `cargo test -p rcommander-fs-remote --test smb_integration -- --ignored` | `RCOMMANDER_SMB_TEST_HOST`, `RCOMMANDER_SMB_TEST_SHARE` (vyhrazený jednorázový share), `RCOMMANDER_SMB_TEST_USER`, `RCOMMANDER_SMB_TEST_PASSWORD`; volitelně `RCOMMANDER_SMB_TEST_PORT` (445), `RCOMMANDER_SMB_TEST_DOMAIN`, `RCOMMANDER_SMB_TEST_DIR` (výchozí `/`) | test se přeskočí, pokud chybí `RCOMMANDER_SMB_TEST_HOST` |
| Klíčenka (skutečný roundtrip) | `RCOMMANDER_KEYRING_TEST=1 cargo test -p rcommander-fs-remote --test keyring_integration system_keyring_roundtrip -- --ignored` | `RCOMMANDER_KEYRING_TEST=1` a běžící Secret Service v izolované session (vlastní testovací profil; test položku po sobě smaže) | bez `RCOMMANDER_KEYRING_TEST=1` se test přeskočí; pomocný ignorovaný child test `missing_service_child` je součástí výchozího offline testu `missing_service_is_reported_without_crashing` a spouští se s neplatnou D-Bus adresou |

Offline protějšky těchto testů nepotřebují žádný server: FTP/FTPS používá
vestavěný loopback server v `crates/fs-remote/src/ftp/test_server.rs`
(in-memory souborový systém, testovací self-signed certifikát přes `rcgen`),
SMB používá in-memory fake interního seamu `SmbOps` a SFTP ověřuje validaci,
`known_hosts` a mapování chyb v `crates/fs-remote/src/sftp/tests.rs`.

### Scénář 6 (`SPEC.md` §7) — ověření

| Část scénáře | Offline ověření (výchozí testy) | Volitelný live test / ruční krok |
|---|---|---|
| FTP, přenos oběma směry | `scenario_6_plain_ftp_transfers_both_ways_and_preserves_target_on_interruption` (dvě loopback instance, Server A → Server B i B → A) | `plain_ftp_round_trip_against_local_server` (upload, download, copy, move, rename) |
| FTPS s ověřením certifikátu | `scenario_6_ftps_transfers_both_ways_and_preserves_target_on_interruption` a `ftps_verifies_the_certificate_before_sending_credentials` | `explicit_ftps_round_trip_against_local_server` s `RCOMMANDER_FTP_TEST_CA_CERT` |
| SFTP klíčem a přes SSH agent | validace `SftpConfig`, ověření `known_hosts` (známý/neznámý/změněný klíč, TOFU), profil s `auth = "agent"` nepoužívá klíčenku | `sftp_key_round_trip_against_a_local_server` a `sftp_agent_round_trip_against_a_local_server` proti izolovanému `sshd` |
| SMB/Samba | 37 fake-seam testů backendu (bezpečný zápis, kopie, přesun, mazání bez následování odkazů) | `smb_round_trip_against_local_server` proti izolovanému `smbd` |
| Přerušení nepoškodí původní cíl | `scenario_6_*` zruší přenos před instalací a simuluje selhání `STOR`; původní `keep.bin` zůstane beze změny a po sobě není žádný dočasný soubor. Dále `transfer::tests::cancellation_*`, `failure_in_the_middle_*`, `install_rename_failure_*`, `content_verification_failure_*` a TUI `transfer_worker::tests::cancellation_preserves_target_and_source_and_ui_handles_input_while_running` | ručně na izolovaném serveru: cílový soubor existuje, přenos přerušte (zrušení workeru nebo uzavření spojení) a ověřte, že původní cíl má stejný obsah/checksum a v cílové složce nezůstala dočasná data |

**Stav ověření (2026-12-24):** všechny offline testy scénáře 6 a TUI testy
připojení a přenosů prošly. V tomto prostředí nejsou dostupné `sshd`,
`smbd`/`smbclient`/`smbpasswd` ani izolovaná Secret Service, proto se
volitelné live testy SFTP, SMB a skutečný keyring roundtrip nespustily;
v `TASKS.md` a `PROGRESS.md` je to uvedené jako omezení prostředí. Před
ruční akceptací na jiném stroji je spusťte podle tabulky výše v
jednorázovém kontejneru. Offline průchod testů nenahrazuje live ověření
proti skutečnému serveru, ale etapa 6 je včetně uživatelského napojení
(E6-T08) **DONE**.

### Známá omezení etapy 6

- **Napojení do TUI (E6-T08):** aplikace načítá `[connections] profiles`
  a TUI připojuje vybraný profil přes `SystemProfileConnector` na pozadí;
  tajné údaje se nikdy nedostanou do chybového oznámení (sdílený backend
  vrací jen bezpečně naformátované chyby). Vzdálené panely odmítají lokální
  otevření/editor/spuštění/náhled/hledání/archivy, protože by předávaly
  vzdálenou cestu lokálním nástrojům. Kopie do druhého panelu a přesun mezi
  různými backendy běží přes transfer worker; existující cíl přenos bez
  nahrazení odmítne a zachová zdroj i původní cíl (tichý overwrite neexistuje).
- Explicitní FTPS (`AUTH TLS`) je podporované; implicitní FTPS ne.
- SFTP a SMB nedeklarují `atomic_rename`, `chmod`, `chown`, `symlink`,
  `hardlink` ani `resume`; nepodporované metody vrací `Unsupported`.
- SMB používá jen pojmenované účty, nepoužívá DFS ani automatický reconnect
  a nevynucuje šifrování (podepisování je aktivní vždy).
- `streaming = true` označuje proudové operace uvnitř backendů (FTP
  `download_to`/`upload_from`, chunkované SFTP/SMB kopie); přenosy mezi
  servery přenášejí soubor celý přes `read_file`/`write_file`, takže průběh
  je hlášen po fázích a dokončených souborech, ne po bajtových blocích.
  Fronta přenosů (E7-T01) je mimo render smyčku a kooperativně ruší se
  zachováním zdroje i původního cíle. Pauza (`Alt+Shift+S`) zastaví přenos
  jen na bezpečném checkpointu, staging zůstane izolovaný a existující cíl se
  nemění; pokračování (`Alt+Shift+R`) naváže na téže operaci. Obnovení
  přerušeného přenosu je podmíněné `Capabilities::resume` obou backendů
  (`ensure_resume_supported`); nepodporovaný backend vrátí `Unsupported`
  s důvodem a data se nesimulují ani neztratí. Ověření integrity (E7-T04),
  jednosměrná synchronizace adresářů s plánem a dvoufázovým potvrzením
  mazání (E7-T05; obousměrná 191 není dostupná a plán s konfliktem se
  odmítne), log operací bez tajných údajů a úplné vynucení read-only (E7-T06,
  ADR-057) jsou hotové.

## Vlastní akce, kontextové nabídky a asociace

- **Bezpečnost spouštění (funkce 159):** vlastní akce je vždy program +
  pole argumentů (`std::process::Command`), nikdy shellový řetězec ani
  interpolace cesty do příkazové řádky. Program nesmí obsahovat `{path}`;
  v argumentech se placeholder nahradí nejvýše jednou přesnými bajty
  `OsStr`, takže mezery, uvozovky, `;`, `$()`, nové řádky ani non-UTF8
  bajty nezmění hranice argumentů. Validace konfigurace i běhová validace
  v `Launcher` odmítnou prázdný/řídicí program, řídicí argumenty a více
  placeholderů. `run_custom_action` nejprve ověří cestu (`validate_path`),
  takže relativní, prázdné a NUL cesty se odmítnou před spuštěním procesu.
- **Hranice kontextu a read-only (funkce 160, 198):** vlastní položky
  kontextové nabídky se vážou pouze na nakonfigurovaný kontext a jsou
  připojené za vestavěné položky, takže nemohou odstranit ani přepsat
  výchozí ovládání. Vlastní akce se odmítnou na vzdáleném panelu (cesta
  by nepatřila lokálnímu programu) a v read-only režimu je odmítne jak
  fronta `App`, tak obranná kontrola event loopu; odmítnutí i výsledek se
  zalogují jako `OperationKind::CustomAction` bez obsahu souborů nebo
  tajných údajů. Externí program však může dělat cokoli, co dovolí
  oprávnění procesu; aplikace ho nesandboxuje a varování read-only režimu
  pro externí shell zůstává.
- **Asociace (funkce 161):** výslovná asociace přepíše výchozí chování
  pouze pro nakonfigurovanou příponu a jen když je akce známá a
  validovaná; bez záznamu se cesta předá systémové asociaci MIME přes
  `gio open` (nebo internímu archivu podle stávajících pravidel). Adresáře
  a spustitelné soubory se asociací nespouštějí. Testy používají jen
  falešné skripty a `tempfile` adresáře, nikoli skutečné uživatelské
  soubory ani shell příkazové řádky.

## Integrovaný příkazový řádek

- **Bezpečný parser a raw bajty (funkce 165–168):** `command_line` drží
  vstup jako `Vec<u8>` a `parse_command` vrací buď `ParsedCommand::Program`
  (program + `Vec<OsString>` argumenty), nebo `ParsedCommand::Shell` pouze
  pro výslovný úvodní `!`. Bílé znaky oddělují argumenty; jednoduché
  uvozovky zachovají každý bajt, dvojité uvozovky povolí escape zpětným
  lomítkem, zpětné lomítko mimo uvozovky escapuje další bajt. Žádné
  proměnné, glóby, přesměrování, roury ani zpětná volání se v normálním
  příkazu neinterpretují. Neplatná syntaxe (prázdný příkaz, neuzavřená
  uvozovka, visící escape, NUL bajt, prázdný program) zůstane v editaci
  s oznámením a nic nespustí.
- **Spouštění bez shellu (funkce 165, 166):** `Launcher::run_command`
  znovu ověří program (neprázdný, bez NUL/řídicích znaků), každý argument
  (bez NUL) a volitelný pracovní adresář (`validate_path`), poté spustí
  `std::process::Command` přímo s `OsString` argumenty. Mezery, uvozovky,
  `;`, `$()` ani non-UTF8 bajty nemění hranice argumentů; pracovním
  adresářem je aktuální adresář aktivního lokálního panelu. `!skript` je
  jediná cesta k shellu: `Launcher::run_shell_command` ověří neprázdný
  skript bez NUL a předá jej jako jediný argument `sh -c` (v testech
  falešný shell). Event loop pro tento případ uvolní terminál, spustí
  program nebo explicitní shell a po návratu (i chybě) terminál obnoví;
  selhání programu nebo nenulový exit se zobrazí jako oznámení.
- **Historie a doplňování (funkce 167, 168):** `CommandHistory` je
  omezená paměťová historie (výchozí kapacita 200, bez prázdných položek
  a po sobě jdoucích duplicit), zcela oddělená od `DirectoryHistory`
  panelů. Doplňování `Tab` pouze čte adresář aktuálního lokálního panelu
  a pracuje nad raw bajty: non-UTF8 názvy vloží beze změny, mezery
  a metaznaky escapuje zpětným lomítkem, skryté položky nabídne jen pro
  prefix s tečkou, chybějící adresář nebo nejednoznačnost ohlásí bez pádu.
- **Read-only a log (funkce 198):** `App` odmítne příkaz už při potvrzení
  v read-only režimu i na vzdáleném panelu, ponechá řádek uzavřený bez
  historie a zobrazí oznámení s `READ-ONLY · external shells unrestricted`.
  Event loop znovu kontroluje podstrčený/starý požadavek a odmítne ho.
  Výsledek se loguje jako `OperationKind::CommandLine` nebo
  `OperationKind::Shell` (`Succeeded`/`Failed`/`Refused`) bez obsahu
  souborů nebo tajných údajů; neplatné požadavky se před spuštěním
  odmítnou. Stejně jako u ostatních externích programů aplikace proces
  nesandboxuje a varování připomíná, že shell mimo ni nelze omezit.
- **Výjimka `Ctrl+C`:** během editace příkazového řádku `Ctrl+C` zruší
  vstup bez spuštění a bez ukončení aplikace; mimo editaci zůstává
  globální okamžité ukončení. `Esc` ruší vstup vždy.

## Log operací, read-only režim a externí shell

### Příkaz nad výběrem (funkce 174–176)

- Program/interpreter a jeho argumenty se spouštějí přímo přes
  `std::process::Command`; cesty se připojují jako samostatné `OsString`
  argumenty. Mezery, shellové metaznaky i non-UTF8 bajty zůstávají přesné.
- Použijí se označené položky, nebo aktuální položka, pokud žádná značka
  není. Prázdný panel akci odmítne s oznámením. Limit je 1 024 argumentů;
  vyšší počet se odmítne ještě před spuštěním. Explicitní `!` shell je v této
  akci zakázán, aby se cesty nikdy nevkládaly do shellového řetězce.
- Read-only režim příkaz odmítne. Externí programy běží s oprávněními
  uživatele a aplikace je nesandboxuje.

### Git status v panelu (funkce 177)

- `git status --porcelain=v1` se spouští jako program + literální argumenty
  na workeru; přesná cesta aktivního lokálního adresáře se předává jako
  `OsString`. Výstup se pouze klasifikuje jako čistý/změněný a názvy souborů
  se neparsují ani nezobrazují.
- Kontrola nic nemění. Chybějící Git, adresář mimo repozitář a chyba příkazu
  mají odlišné stručné stavy. Zastaralý výsledek pro předchozí adresář se
  nevykreslí. Funkce 178 a 179 zůstávají nedostupné.

### Interaktivní shell a terminál (funkce 169–171, 173)

- Výchozí shell, Bash, Zsh a terminál se spouštějí přes
  `std::process::Command` jako program + literální argumenty, bez implicitního
  shellu. Cesta aktivního lokálního panelu se předává jako `current_dir`; u
  nakonfigurovaného terminálu lze `{path}` nahradit v nejvýše jednom argumentu.
- Před spuštěním se obnoví normální režim terminálu TUI. Po návratu, chybě
  spuštění i nenulovém exit kódu event loop znovu inicializuje TUI; chybu
  zobrazí jako oznámení. Konfigurace určuje programy v `[external]` a klávesy
  v `[keybindings]`.
- Read-only režim akce odmítne a zapíše `Refused`. Externí shell spuštěný
  mimo aplikaci ani jeho potomky aplikace nesandboxuje.

- **Log operací (197):** `rcommander_core::oplog` vede typované záznamy
  `OperationLogEntry` (druh operace, stav, přesné cesty a detail) a
  `OperationLog` s omezenou kapacitou; emitované záznamy jdou přes
  `tracing::info!`. Záznam nemá pole pro obsah souborů ani přihlašovací
  údaje. Detail prochází sanitizací: citlivé klíče (`pass`, `pwd`, `secret`,
  `token`, `apikey`, `api_key`, `credential`, `authorization`, `cookie`,
  `private_key`, `session`, `content`, `payload`, `body`, `data`), userinfo v
  URL, `Authorization`/`Basic`/`Bearer`, řádky FTP `PASS` a bloky soukromých
  klíčů se nahradí `<redacted>`. Log proto neobsahuje hesla, tokeny ani obsah
  souborů; testy to ověřují na sanitizéru, emitovaném záznamu, kopírovacích a
  archivních operacích, synchronizaci a přenosech.
- **Vynucení read-only (198):** Konfigurace `general.read_only = true`
  (nebo `ShellOptions::read_only`) nastaví režim při startu. Backendová
  vrstva obalí oba panely i nově připojené profily `ReadOnlyBackend`, který
  deleguje čtení a schopnosti a každý zápis odmítne typovanou chybou
  `CoreError::ReadOnly`; UI navíc odmítá zápisové akce a dialogy a event loop
  znovu kontroluje i podstrčené/staré požadavky. Read-only blokuje vytvoření
  souboru/adresáře, přejmenování, dávkové přejmenování a Undo, kopii, přesun,
  kopii do druhého panelu, trvalé mazání, symbolické/pevné odkazy,
  chmod/chown, archivní extrakci/tvorbu/přidání, plánování i provádění
  synchronizace a přenosy; čtení, archivní test integrity a systémové
  otevření přes GIO (`Enter`) zůstávají dostupné. Externí editor, spuštění
  programu, vlastní akce a integrovaný příkazový řádek včetně explicitního
  shellu se odmítnou.
- **Jednorázové sudo pro chmod/chown (182–183, E8-T06):** při startu se
  kontroluje UID procesu. Běžící aplikace jako root je označena ve stavovém
  řádku a automatickou nabídku sudo nedostane. Při chmod/chown se nejdřív
  vždy zkusí lokální backend; až jeho `PermissionDenied` může nabídnout
  potvrzení jedné operace. Dialog zobrazuje druh změny a přesnou cestu.
  Read-only režim ani vzdálený backend sudo nepovolí. Po potvrzení TUI uvolní
  terminál a spustí `sudo` přímo s argumenty `-- chmod|chown -- ...`, bez
  shellu a bez dalšího příkazu. Cesty zůstávají `OsString`, včetně non-UTF8.
  Zrušení nic nespouští. Toto minimum se vztahuje pouze na chmod/chown;
  kopírování, přesuny, mazání a jiné zápisy se přes sudo neeskalují.
- **Varování pro externí shell:** Aplikace nemůže omezit shell ani programy
  spuštěné mimo ni. Stavový řádek proto v read-only režimu zobrazuje
  `READ-ONLY · external shells unrestricted` (i během editace příkazového
  řádku); toto omezení je vědomé a není vydáváno za sandbox operačního
  systému.

## Regresní pokrytí etap 7 a 8

- E8-T01 až E8-T07 mají offline testy pro vlastní akce, raw argumenty a
  explicitní shell, Git worker a zastaralé výsledky, omezené sudo pro
  chmod/chown a načítání/ukládání poslední relace. Testovací procesy běží
  nad `tempfile` nebo fake programy; skutečné sudo, produkční data a externí
  servery se při workspace testu nepoužívají.
- `cargo test --workspace` a ostatní povinné kontroly etapy 8 prošly.
  Izolované FTP/FTPS/SFTP/SMB/keyring live testy jsou označené `#[ignore]`
  a vyžadují služby popsané výše; jejich vynechání není vydáváno za úspěšný
  live test.

## Akceptační scénáře a limity etapy 7

- **Scénář 9 (`SPEC.md` §7):** `crates/tui/tests/acceptance.rs` ověřuje
  cestu `SynchronizeDirectories` → plánovací worker → dialog → první
  `Enter` pouze otevře potvrzení trvalého mazání → `Cancel` nechá oba
  adresáře beze změny → druhé potvrzení → worker provede kopii, aktualizaci
  a mazání. Bez výslovného potvrzení se cíl nemaže ani nemění.
- **Přerušení přenosu a responzivita:** stejný soubor testů ověřuje
  zrušení přenosu blokovaného ve čtení zdroje při souběžnosti 1. Druhý
  přenos čeká ve frontě, UI zvládá otevřít a zrušit paletu, zrušený přenos
  zachová původní cílový soubor i zdroj, uklidí dočasná data a čekající
  přenos pak doběhne. Přenosy nepoužívají skutečná uživatelská data.
- **Pokrytí:** fronta a stavy (`core::queue`), pauza/resume a souběh
  (TUI `transfer_worker`), interní integrita (`fs_local::copy`), synchronizační
  plán a dvoufázové potvrzení (`search::compare`, TUI `sync_dialog`/`sync_worker`),
  sanitizace logu a read-only hranice (`core::oplog`/`readonly`, TUI
  backend/UI/event loop) jsou pokryté offline testy. Podrobnosti jsou v
  ADR-052 až ADR-058.
- **Známá omezení:** synchronizace je jen mezi dvěma lokálními panely
  různých adresářů, obousměrná synchronizace 191 není dostupná; skutečný
  backendový resume je `false` (obnovení přerušeného přenosu vrátí
  `Unsupported` bez změny dat); průběh je po fázích/souborech, ne po
  bajtových blocích; read-only neomezuje shell spuštěný mimo aplikaci a UI
  na to upozorňuje; volitelné live SFTP/SMB/keyring testy jsou `#[ignore]`
  kvůli chybějícím izolovaným službám v prostředí.

## Testy

`crates/app/src/launch.rs` testuje s falešnými skripty `gio`, editoru,
příkazového řádku a explicitního shellu v izolovaných dočasných adresářích:
předané argumenty (včetně mezer, shellových metaznaků a non-UTF8 bajtů),
pracovní adresář, nenulový exit kód, chybějící program, přesně jedno
nahrazení `{path}`, non-UTF-8 cestu, odmítnutí spustitelného souboru pro
GIO, odmítnutí relativní/NUL/prázdné cesty a ověření potvrzeného spuštění.
`crates/tui/src/command_line.rs` testuje parser, raw-bajtovou editaci,
historii, doplňování a escaping; `app.rs`, `ui.rs` a `lib.rs` ověřují
zadání, zrušení, neplatný příkaz, oddělenou historii, non-UTF8 doplnění,
read-only/vzdálené odmítnutí, varování, vykreslení a logování. Žádné
skutečné uživatelské soubory se nepoužívají.

Archivy testuje `crates/archive` s deterministickými fixture v
`tests/fixtures/archives/` (README popisuje obsah a regeneraci) a s dočasnými
archivy vytvořenými v `tempfile` (včetně šifrovaných ZIP/7z): bezpečné
čtení, extrakce, tvorba, přebalení, integrita, hesla, limity, traversal,
symlinky, read-only a chybějící nebo selhávající externí nástroje. TUI
integraci archivů pokrývají testy `crates/tui` přes `TestBackend` (vstup do
archivu, navigace, extrakce na pozadí, chybové cesty s přesnou cestou,
klávesové mapování, malý terminál, read-only blokace). Žádná reálná
uživatelská data se nepoužívají.

Vzdálené TUI napojení testují `crates/tui` zcela offline s fake
`ProfileConnector` a `FakeRemoteBackend` nad dočasným adresářem: otevření
profilů z akce i palety, asynchronní připojení a navigaci, chybu připojení
bez pádu, omezení lokálních akcí a kontrolu `Capabilities`, kopii z palety
přes transfer worker, zrušení se zachováním zdroje a původního cíle,
přesun mezi backendy včetně selhání, přenos mezi dvěma profily a vykreslení
dialogu/označení panelu. `crates/app` ověřuje načtení `[connections]` bez
citlivých údajů; testy nepoužívají reálné servery, klíčenku ani uživatelské
adresáře.

Read-only režim a log operací testují `crates/core/src/{readonly,oplog}.rs`
bez terminálu a sítě: delegování čtení, odmítnutí každého zápisu, sanitizaci
hesel/tokenů/URL userinfo/autorizačních hlaviček/FTP `PASS`/soukromých klíčů,
omezený log a emitované typované záznamy bez tajných údajů a obsahu.
`crates/tui` pokrývá read-only obal lokálního i připojeného backendu,
průřez všech zápisových akcí bez vytvoření požadavku, zachycení logu bez
hesel/obsahu, podstrčené požadavky v event loopu (editor/spuštění odmítnuty,
GIO otevření povolené, vytvoření/přejmenování/dávkové přejmenování/Undo/
kopie/přesun/mazání/odkazy/chmod/chown, archivy, synchronizace a přenosy),
read-only archivní worker a varování stavového řádku; `tests/acceptance.rs`
ověřuje kromě read-only archivního scénáře také scénář 9 se dvoufázovým
potvrzením mazání a zrušení blokovaného přenosu ve frontě se zachováním
původního cíle a responzivitou UI. Testy používají `tempfile` a izolované
fake backendy, nikoli reálná uživatelská data.

Vlastní akce, kontextové nabídky a asociace (E8-T01) testují
`crates/config/src/model.rs` a `crates/config/tests/example_config.rs`
(parsování, výchozí hodnoty, validace ID/programu/argumentů/kontextů/
přípon a explicitní lookup asociace), `crates/tui/src/{palette,ui}.rs`
(vlastní položky v paletě a kontextové nabídce, zachování výchozích položek
a vykreslení), `crates/tui/src/app.rs` (vazby na soubor/adresář/panel,
výběr cílového adresáře, přednost výslovné asociace před GIO i archivem,
read-only a vzdálené odmítnutí) a `crates/app/src/launch.rs` s falešnými
skripty (spuštění programu + argumentů bez shellu, mezery, metaznaky,
non-UTF8 cesta, chybějící program, neplatná akce, nenulový exit);
`crates/tui/src/lib.rs` ověřuje log `CustomAction` a odmítnutí read-only.
Testovací programy jsou jen dočasné skripty v `tempfile`, nikoli reálné
uživatelské soubory.
