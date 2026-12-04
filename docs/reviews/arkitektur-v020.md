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

## Fördjupning inför v0.2.1

Bildåtergivningen har en separat, begränsad PNG-cache för återkommande blinkbilder. Vanliga statiska bilder delas redan med föregående ram; gamla klockslag och latensetiketter sparas därför inte i cachen. Den delar kodade blinkbilder genom `Arc`, töms vid layout-/ikonrevision och behåller inte hållprogress. När ingen synlig ruta blinkar släpps även postreserven. Gränserna är 64 poster och 128 KiB räknad bild-/nyckeldata; allokeringsadministration tillkommer. Räknande prov visar att 102 växlande blinkramar behöver två rasteriseringar. Ett ritfel publicerar ingen halvfärdig ram: den tidigare bilden bevaras och nästa uppdatering försöker igen.

En kontrollerad jämförelse av byggprofiler gav 10,10 MB exe mot föregående 19,32 MB. Releaseprofilen använder därför storleksoptimering och en codegen-enhet, med LTO och statisk Windows-CRT. Detta är ett filstorleksmått och ska inte förväxlas med fysisk minnesanvändning. En separat typsnittsfix undviker att ladda hela reservtypsnittet när en etikett innehåller radbrytning. Åtta före/efterbilder hade identiska pixelhashar; den isolerade renderprocessens privata commit minskade med cirka 2,41 MiB för det berörda fallet.

En isolerad Windows-mätning med en separat lokal HTTP-server jämförde två block med 100 curl-anrop och två block med 100 anrop via återanvänd native HTTP-klient efter uppvärmning. Föräldraprocessens CPU-kostnad var 30,00–37,19 ms per curl-anrop och högst 0,16 ms per native-anrop vid Windows räknarupplösning. Övervakningen använder därför en delad klient per `ServerIo`, som skapas vid första användningen utan nya beroenden. Klientbygget sker utanför async-trådarna. Totaltidsgränsen omfattar initialisering, svarshuvuden och strömning av hela kroppen; kroppen lagras inte. Omdirigering och automatiska återförsök är avstängda. Mikroprovet mäter localhost, inte HTTPS mot verkliga servrar eller hela appens vilolast.

Processskapande ligger i en liten intern adaptermodul. Skapandet lämnar async-trådarna och ingår i anropets totaltidsgräns. Avbruten väntan stoppar köat arbete; ett OS-skapande som redan inletts kan slutföras, men en övergiven ägd barnresurs släpps. Deterministiska spärrprov täcker köad och pågående avbrytning, timeout, buffrat resultat och exakt en ägaröverföring. MCP:s Windows-JobObject och KillOnDrop finns kvar. Inga I/O- eller protokollberoenden har flyttats till core.
