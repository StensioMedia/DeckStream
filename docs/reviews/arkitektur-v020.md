# Arkitekturprov inför v0.2.0

Granskning och prov utförda 2026-12-04. Den deklarerade lokala Cargo-grafen följer byggplanens lager:

| Paket | Tillåtna lokala beroenden | Observerat |
|---|---|---|
| deckstream-core | Inga | Inga |
| deckstream-adapters | core | core |
| deckstream-server | core | core |
| deckstream | core, adapters, server | core, adapters, server |

Inga cykler eller otillåtna lokala paket hittades. Core har endast de godkända externa beroendena serde och serde_json.

## Automatiska kontrakt

[Arkitekturgrinden](../../tools/test-architecture.py) läser TOML med Python-standardbiblioteket och kontrollerar normal-, dev- och build-beroenden, inklusive målplattformsvillkor. Den löser workspace-arv, alternativa beroendenamn och lokala sökvägar innan lagerreglerna tillämpas. Lokala Cargo-överlagringar och build-skript i core kräver ett uttryckligt arkitekturbeslut och avvisas av den nuvarande grinden.

[Kontrollmodulen](../../tools/architecture_contracts.py) granskar också konkreta anrop till standardbibliotekets resurs- och I/O-API:er i core. Tokeniseringen hoppar över kommentarer, nästlade blockkommentarer, strängar, råsträngar och teckenliteraler. Direkta anrop, grupperade importer, uttryckliga alias och typanrop med turbofish kontrolleras. Portarnas `std::io::Result`/`Error`, `Duration`, inbäddade resurser och rena IP-adress-/sökvägsoperationer tillåts.

Källkontrollen är ett avgränsat skydd för kända standardbiblioteksanrop och resurskonstruktorer. Den är inte en fullständig Rust-typanalys: indirekta funktionspekare, godtyckliga makroexpansioner och wildcard-importer bevisas inte I/O-fria. Cargo-gränserna gäller oberoende av denna kompletterande kontroll. Ingen allmän blacklist över `std::io` används.

## Verifiering

Kört: `python -B tools/test-architecture.py` med Python 3.12. Den verkliga repografen och tio isolerade kontraktsprov är gröna. Storlekskontrollen är också grön.

De negativa proven skriver separata minimala Cargo-projekt under `target/architecture-tests`. En förbjuden, aliaserad kant från core till app gav både `forbidden layer edge deckstream-core -> deckstream` och `Dependency cycle`. Andra prov upptäckte adapters → server, otillåtna externa core-beroenden i dev/build/plattformstabeller, en förbjuden kant via workspace-arv, okända lokala paket, lokal Cargo-patch och ett core-build-skript. Ett separat prov verifierade att den samlade repokontrollen läser och avvisar ett verkligt I/O-anrop i fixturens core-källfil. Inga spårade felversioner eller aktiva appdata användes.

Grinden körs från [tools/check.ps1](../../tools/check.ps1), även med `-RustOnly`. Standardkommandot är `python`; annan Python 3.11 eller senare kan väljas med `-Python SÖKVÄG`. Befintlig [Windows-CI](../../.github/workflows/check.yml) installerar Python 3.13 och anropar redan check.ps1, så samma grind ingår där utan en extra parallell CI-väg.

Detta prov verifierar arkitekturkontrakten. Uppgifter om v0.2.0:s faktiska arbetsminne, CPU och knapprespons kräver de separata driftmätningarna.
