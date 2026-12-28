# Závěrečné ověření na Ubuntu

Tento postup je určen pro poslední kontrolu E9-T05. Jde o spuštění testů
workspace a ověření release CLI; neprovádí změny v běžných uživatelských
souborech. Neprováděj skutečné sudo operace ani testy proti produkčním
serverům.

## Povinné příkazy

Spusť je z kořene repozitáře a při první chybě oprav příčinu před dalším
během:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release
```

Ulož celý výstup do `log-cargo.txt`. Sedm live testů FTP/FTPS, SFTP a
Secret Service zůstává `#[ignore]`, protože vyžadují izolované služby;
`cargo test --workspace` je úspěšný i s nimi ignorovanými. Neodstraňuj
`#[ignore]` ani nepoužívej produkční endpointy.

## Kontrola release binárky

Po úspěšném release buildu ověř, že binárka na Ubuntu startuje a vypíše CLI
výstup:

```bash
target/release/rcommander --version
target/release/rcommander --help
```

TUI chování pokrývají workspace testy přes `TestBackend`; ruční průchod
dialogy není pro tento závěrečný test vyžadován. Zaznamenej Ubuntu verzi a
zda oba CLI příkazy skončily úspěšně.

## Co tento běh dokládá

- E9-T03: automatické workspace testy a evidenci scénářů v
  [`acceptance.md`](acceptance.md); neprokazuje dostupnost vzdálených služeb.
- E9-T04: ukázková konfigurace se parsuje v integračních testech a README
  obsahuje sestavení i instalaci samostatné binárky bez DEB.
- E9-T05: povinné Rust kontroly, release build a start release binárky na
  Ubuntu.

Při chybě zkopíruj do `log-cargo.txt` celý výstup a připiš přesný příkaz,
který selhal. Úspěšný release build sám o sobě nepotvrzuje spuštění binárky;
zaznamenej obě části zvlášť.
