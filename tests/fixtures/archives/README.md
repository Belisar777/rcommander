# Fixtures archivů (etapa 5)

Tato složka obsahuje malé deterministické archivy používané integračními testy
`crates/archive` a akceptačními scénáři etapy 5 (funkce 090–093, 095–096,
099–103, 105–107). Neobsahují žádná reálná uživatelská data; všechny soubory
vznikly generátorem `generate.py` s pevným časem `2026-01-01 00:00:00 UTC`.

## Přehled

| Prefix | Obsah | Bezpečnostní význam |
|---|---|---|
| `sample.*` | `top.txt`, `sub/b.txt`, prázdný adresář `empty`, symlink `link.txt -> top.txt` | běžné čtení, extrakce, integrita a přebalení |
| `empty.*` | prázdný archiv | prázdné archivy bez falešného kořene |
| `traversal.*` | jediná položka `../../escape` | path traversal musí být odmítnut před zápisem |
| `absolute.*` | jediná položka `/etc/passwd` | absolutní cesta musí být odmítnuta |
| `symlink-escape.*` | symlink `link -> ../../escape` | nebezpečný symlink musí být odmítnut |

Každý prefix existuje ve formátech:

- `.zip`, `.tar`, `.tar.gz`, `.tar.xz` — nativní čtení i zápis (TAR.XZ je
  pouze pro čtení, přidání do něj je odmítnuto);
- `.7z` — vyžaduje externí `7z` (generátor i testy);
- `.rar` — pouze čtení a extrakce přes `unrar`; tvorba RARu je podle
  `SPEC.md` (096) zakázaná, proto `absolute.rar` i ostatní RAR fixture vznikly
  přímým zápisem hlaviček v `generate.py` bez nástroje `rar`.

Výjimka: `absolute.7z` záměrně neexistuje, protože nástroj `7z` při vytváření
archivu nedovolí uložit absolutní cestu do archivu; absolutní cesty se proto
testují pro ZIP, TAR/TAR.GZ/TAR.XZ a RAR.

## Regenerace

```bash
python3 tests/fixtures/archives/generate.py tests/fixtures/archives
```

Generátor potřebuje `python3` a `7z` (pro `.7z` fixture); RAR zapisuje přímo
bez `rar`. Výstup je deterministický (pevné `mtime`, uživatelé/skupiny 0 a
prázdné názvy v TAR hlavičkách). Fixture se v testech nemodifikují; testy
pracují s kopiemi v `tempfile`.

## Testované scénáře

- `crates/archive/tests/read_archives.rs`: detekce podle magic bytes bez
  ohledu na příponu, deterministické řazení, traversal, absolutní cesty a
  escapující symlinky pro všechny formáty.
- `crates/archive/tests/extract_archives.rs`: bezpečná extrakce vybraných
  položek, cílové symlinky, kolize, limity a odmítnutí traversal/absolutních
  cest/escapujících symlinků ještě před vytvořením cíle.
- `crates/archive/tests/create_archives.rs`, `add_archives.rs`,
  `integrity_passwords.rs`: tvorba, přebalení, integrita, hesla a chybějící
  externí nástroje.
