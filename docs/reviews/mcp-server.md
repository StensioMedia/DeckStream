# Oberoende granskning av MCP-servern

2026-12-04. Granskningen utfördes separat från implementationen av MCP-server och applikationskoppling.

## Omfattning

Granskade `crates/server/src/mcp.rs`, `mcp/tools.rs`, `mcp/bridge.rs`, `crates/app/src/mcp.rs`, HTTP-värden, hemlighetslagringen, den gemensamma sparvägen och CLI-grenen för `--mcp`. Testerna kör appens verkliga axum/rmcp-server över en tillfällig loopbackport med isolerade filer under projektets `target/test-runs` och hemligheter i minnet.

## Fynd och åtgärder

| Fynd | Utfall |
|---|---|
| MCP-layoutsparning klonade konfiguration innan disklåset togs. En klient med gissad framtida revision kunde vänta bakom en betrodd sparning och därefter återställa äldre kommando-/anslutningskonfiguration. | Huvudagenten flyttade konfigurationshämtningen till den gemensamma sparvägen under disklås. En deterministisk regression parkerar MCP-anropet på låset, byter betrodd konfiguration och verifierar att den nya konfigurationen bevaras. Grönt. |
| Ett nytt `cmd`-statusfält i en MCP-layout kunde automatiskt börja köra ett tidigare konfigurerat förgrundskommando utan direkt knapptryckning. | Huvudagenten spärrade nya kommando-id:n bland kommandorutorna vid MCP-sparning. Test verifierar både spärren och att redan lokalt granskade kommandorutor får bevaras. Grönt. |
| Fel från hämtning av MCP-token ersattes med tom sträng utan lokal förklaring. | Huvudagenten lade efter granskningen till ett generiskt loggmeddelande om credentialfelet och behöll stängt läge. Ingen autentiseringsförbikoppling finns eftersom tom förväntad token aldrig accepteras. |

Efter korrigeringarna identifierades inga kvarvarande blockerande fynd i den granskade serverdelen.

## Genomförda prov

`cargo test --locked -p deckstream integration::mcp_server -- --nocapture`: nio godkända prov. Lokal nätverksåtkomst behövde tillåtas för testservern. Första råa HTTP-provhjälpen behövde kompletteras för SDK:ns chunked- och SSE-svar; den officiella SDK-klienten fungerade direkt.

- Eget MCP-token skiljer sig från hook-token och redigerarsession. Fel token nekas. Avstängd MCP ger 404 även för en tidigare initierad session.
- Främmande Host och Origin ger 403; dubbla Authorization-rubriker nekas.
- Verktygslistan innehåller exakt fem dokumenterade verktyg. Kommandokörning, knapptryckning, hemlighetsändring och behörighetsbeslut finns inte som anropbara verktyg.
- Status lämnar inte ut konfiguration, layout, hemlighetsvärden eller autentiseringstoken. Reserverade hemlighetsnamn kan inte ersättas via redigerarens hemlighets-API.
- Layoutsparning kontrollerar revision, validerar layout och bevarar konfiguration samt fungerande säkerhetskopia. Föråldrad revision, felaktig startsida och försök till konfigurationsinjektion nekas.
- Sidbyte och ljusstyrka fungerar med giltiga argument, utan att skriva om sparad konfiguration. Felaktiga sidor och ljusvärden nekas.
- En verklig klient från officiella rmcp-SDK:n initierar HTTP-transporten, listar verktyg och anropar status.
- Båda säkerhetsfynden ovan har automatiska regressioner.

Slutgranskningen hittade även varianten att ett tidigare grått `v2: true`-kommandofält kunde räknas som godkänt och aktiveras av MCP. Huvudagenten begränsade jämförelsen till aktiva fält. Ett separat grönt transportprov verifierar nu att aktivering av det inaktiva fältet nekas utan revisions- eller diskändring, medan ytterligare inaktiva fält får sparas. Totalt finns därmed tio MCP-serverintegrationstester.

`tools/check-size.ps1` är grönt för tillagda prov och granskad implementation. Formatering av provfilerna gjordes med Rustfmt.

## Avgränsning

Stdio-bryggan och CLI-grenen granskades i källkod. En full extern `--mcp`-process mot Windows Credential Manager kördes inte, eftersom de isolerade integrationstesterna använder minneshemligheter och inte ska röra ett verkligt Windows-kontos hemligheter. Den officiella HTTP-klientens interoperabilitet är däremot verifierad. Slutliga kvalitetsgrindar, användardokumentation och releasepaket samordnas av huvudagenten.

## Samordnad slutkontroll inför v0.2.1

Huvudagenten har därefter kört en riktig extern `--mcp`-process mot den vanliga Windows-instansen och dess credentiallagring. Initialisering, exakt fem verktyg, status, layout/revision och normal stängning via stdin-EOF verifierades med exitkod 0. Den riktiga XL-decken var ansluten. Tillfälliga provinställningar återställdes byte för byte och den sparade layouten ändrades inte.

Klientgranskningen verifierar återanvändning och serialisering per extern server, en gemensam deadline, utebliven automatisk replay samt stängning vid fel och konfigurationsbyte. Verkliga lokala stdio- och HTTP-servrar används i proven; Windows-proven kontrollerar även att underprocesser stängs. Processstart och native HTTP-klientbygge lämnar async-trådarna, så en långsam start inte låser deras tidsgränser.

Två konkreta rådatavägar hittades i beroendeloggar: SDK:n loggade notifieringar på INFO och SSE-parsern felaktiga rader på WARN. Produktloggen tillåter nu bara författade diagnostikmeddelanden från produktens egna namespaces. Ett isolerat test matar råa notifieringar, transportfel och parserrader med falska hemlighetsmarkörer och verifierar att de inte skrivs, samtidigt som generiska produktvarningar behålls. Den separata åtgärdsloggen är oförändrad.

Efter godkänd granskning av PR #7 hämtar även alla Claude-hookingångar sin befintliga token enbart från Credential Manager. Installationsordningen rättades så att tidigare hookinställningar och miljöreserv bevaras om filbytet misslyckas. Ett deterministiskt Windows-prov låser slutmålet utan delete-share och verifierar felvägen samt säkerhetskopian. Det lokala syntetiska Claude-protokollprovet har en egen relay och läser eller ändrar inga verkliga credentials. MCP-token och hook-token förblir separata.
