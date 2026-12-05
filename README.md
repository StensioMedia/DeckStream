# DeckStream

[English](README.en.md)

DeckStream styr en Elgato Stream Deck XL från Windows, direkt över USB. De 32 knapparna kan visa Claude-sessioner och serverstatus, köra kommandon, skicka kortkommandon och svara på behörighetsfrågor. Layout och inställningar ändras i en lokal webbredigerare.

Programmet är öppen källkod under [MIT-licensen](LICENSE). Det är ett fristående projekt utan koppling till Elgato eller Anthropic.

Källkoden bygger DeckStream 0.3.0. Visa den installerade versionen med `deckstream.exe --version`.

## Starta i Windows

1. Hämta `DeckStream-Windows-x64.zip` från [senaste GitHub-utgåvan](https://github.com/StensioMedia/DeckStream/releases/latest) och packa upp hela arkivet på en beständig plats.
2. Avsluta Elgatos app om den använder decken och anslut din Stream Deck XL.
3. Dubbelklicka på **Starta DeckStream.cmd**. Appen och webbredigeraren öppnas.

Inställningar, ikoner och loggar sparas normalt i `%APPDATA%\DeckStream`. Om det redan finns en syskonmapp `DeckStream-data` bredvid programmets mapp, med en `config.json`, använder startfilen den befintliga datakatalogen. Redigeraren lyssnar bara på den egna datorn, normalt port 47600. Öppna den igen via DeckStreams ikon vid klockan. Från version 0.3.0 är offentliga Windows-utgåvor kodsignerade och tidsstämplade med utgivaren **Stensiö Media Enterprise AB**.

```powershell
.\deckstream.exe --open
```

En egen datakatalog kan väljas med `--data-dir .\mina-inställningar`. Kopiera `config.json`, `layout.json` och `icons/` när du byter dator. Hemligheter behöver läggas in igen via Inställningar; de lagras i Windows Credential Manager. SSH-nycklar hanteras av Windows OpenSSH.

## Prova utan hårdvara

Avsluta först en eventuell DeckStream-instans via systemfältet. Starta sedan:

```powershell
.\deckstream.exe --virtual --open --data-dir .\DeckStream-prov
```

Den virtuella decken använder samma knappmotor och bildåtergivning. Du kan navigera och redigera med musen. Externa åtgärder simuleras, serverpollning är avstängd och provhemligheter sparas i minnet. `--live-io` aktiverar verkliga externa åtgärder även i virtuellt läge.

## Integrationer

Claude Code-hooks installeras från Inställningar. För riktade agentkommandon behövs psmux och en känd panel. Serverövervakning via HTTP och SSH konfigureras med egna adresser och SSH-alias. Läs [serverguiden](docs/server-setup.md) innan du installerar `deck-run` på en Debianserver.

DeckStream har både MCP-server och MCP-klient. En lokal agent kan läsa status och styra layouten genom samma exe i stdio-läge. Knappar kan anropa verktyg på externa stdio- eller Streamable HTTP-servrar, med namngivna hemligheter, tidsgräns och valbar bekräftelse. Anslutningar ställs in under **Inställningar → MCP**. [MCP-guide](docs/mcp.md)

## Bygga från källkod

Du behöver Windows x64, Rust stable med rustfmt och Clippy, Windows C++-byggverktyg, PowerShell 7 och Python 3.11 eller senare med ReportLab. Kör från projektets rot:

```powershell
pwsh -NoProfile -File tools/package.ps1
```

Det bygger med `Cargo.lock` och skapar Windows-paketet i `dist/`. Beroenden, byggfiler och temporära filer placeras i projektets `target/`. Starta det byggda programmet med **Starta DeckStream.cmd**. Det fristående Windows-bygget ligger i `target\x86_64-pc-windows-msvc\release\deckstream.exe`.

För samtliga kvalitetskontroller behövs även cargo-deny, Bash och ShellCheck:

```powershell
pwsh -NoProfile -File tools/check.ps1
```

Kontrollerna kör arkitekturkontrakt med negativa prov, formatering, Clippy, Rust-tester, beroendegranskning, storlekskontroll och serverproven. PDF-manualen byggs med `python -B tools/build-manual.py` i en miljö med ReportLab. Läs [releaseguiden](docs/release.md) för källexport, integritetskontroll och publicering.

- [Användarmanual](docs/manual.md) och [PDF](manual.pdf)
- [Schema för layout och inställningar](docs/schema.md)
- [Serverinstallation](docs/server-setup.md)
- [Licens](LICENSE); beroenden och typsnitt har egna licenser som följer med Windows-paketet.
