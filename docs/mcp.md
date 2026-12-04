# MCP i DeckStream

DeckStream kan både erbjuda verktyg åt en agent och anropa verktyg på andra MCP-servrar. Båda använder det officiella Rust-biblioteket för Model Context Protocol. Din befintliga layout fungerar utan MCP och serveråtkomst är avstängd från början.

## Låt en agent använda DeckStream

Starta DeckStream och öppna **Inställningar → MCP**. Aktivera **Låt MCP-klienter läsa och ändra DeckStream**, spara och välj **Kopiera MCP-inställning för agent**. Lägg till den kopierade posten i agentens MCP-konfiguration. Den innehåller rätt programsökväg och datakatalog men ingen hemlig token.

Agenten startar samma `deckstream.exe` med `--mcp`. Denna process använder stdio och ansluter till den körande appens lokala, autentiserade Streamable HTTP-endpoint `/mcp`. Den tar inte över USB-enheten och startar ingen andra appinstans. Windows-kontot ska vara samma som appens konto. Det fungerar med MCP-klienter som kan starta lokala stdio-servrar.

Exempel, byt programsökvägen till din egen:

```json
{
  "mcpServers": {
    "deckstream": {
      "command": "D:/Apps/DeckStream/deckstream.exe",
      "args": ["--mcp"]
    }
  }
}
```

Använder du en egen datakatalog ska `--data-dir` och katalogen också finnas i `args`. Kopieringsknappen lägger till dem automatiskt. Starta om agentens MCP-anslutning efter byte av port eller datakatalog.

Stdio-bryggan kräver den vanliga Windows-instansen. Den virtuella deckens provhemligheter finns bara i minnet och kan inte hämtas av en separat agentprocess.

### Agentens verktyg

| Verktyg | Funktion |
|---|---|
| `deckstream_status` | Läser anslutning, sida, ljusstyrka, sessioner, kö och pollningsfel. |
| `deckstream_get_layout` | Läser layouten och dess revision. |
| `deckstream_update_layout` | Validerar och sparar en layout med angiven revision och säkerhetskopia. |
| `deckstream_show_page` | Visar en befintlig sida utan att trycka på en knapp. |
| `deckstream_set_brightness` | Sätter aktuell ljusstyrka mellan 0 och 100 procent. |

Layoutuppdateringen kräver revisionen från senaste läsningen; en inaktuell revision nekas. Kommandodefinitioner, anslutningar och hemligheter kan endast ändras i den lokala redigeraren. Nya automatiskt pollade kommandorutor kräver också lokal granskning. Agentens MCP-verktyg kan inte godkänna behörighetsfrågor eller kringgå knapparnas hållskydd.

MCP-servern lyssnar på samma loopbackport som redigeraren. Den har en egen token i Windows Credential Manager, skild från Claude-hooks och redigerarens cookie. Host och Origin kontrolleras. Avaktivera serveråtkomsten i Inställningar om du vill koppla bort agenternas åtkomst.

## Koppla en knapp till ett externt MCP-verktyg

Öppna **Inställningar → MCP → Lägg till MCP-server** och välj ett eget id.

- **Lokalt program (stdio):** ange program och argument, ett per rad. Använd en direkt körbar fil, exempelvis `node.exe` följt av skriptets sökväg. Arbetskatalog kan anges. Programmet körs med ditt Windows-kontos rättigheter.
- **Streamable HTTP:** ange serverns MCP-adress, exempelvis `https://mcp.example.invalid/mcp`. Valfritt Bearer-token anges genom namnet på en sparad hemlighet. OAuth-inloggning och äldre HTTP+SSE-servrar stöds inte i denna utgåva.

Spara servern och tryck **Hämta verktyg**. Välj ett verktyg med **Koppla**, ge kopplingen ett id och fyll i verktygets argument som ett JSON-objekt. Du kan också lägga till en koppling manuellt med ett känt verktygsnamn.

Välj kopplingen på en knapp genom åtgärdstypen **Anropa MCP-verktyg**. Kopplingen kräver **Håll** från början. För ändrande eller känsliga verktyg kan du välja **Håll och tryck igen**. Välj **Ingen** bara när ett direkt anrop är lämpligt; serverns egna säkerhetspåståenden sänker aldrig bekräftelsen automatiskt. En koppling som kräver håll kan inte ligga på Hem.

Spara och använd knappen. Under **Status → Senaste MCP-resultat** visas de senaste resultaten, även verktygsfel. Högst 16 kopplingars senaste textresultat behålls i minnet, med högst 8 192 tecken per resultat. Resultat sparas inte som hemligheter eller i åtgärdsloggen; loggen visar anropets utfall.

### Hemligheter

Spara token eller API-nyckeln under **Inställningar → Hemligheter**. Skriv endast dess namn i MCP-inställningen. För stdio kan fältet **Miljövariabler → namn på hemligheter** exempelvis innehålla:

```json
{"SERVICE_API_KEY": "min-api-nyckel"}
```

Den namngivna hemlighetens värde lämnas då till barnprocessens miljö. Värdet lagras inte i layouten eller MCP-konfigurationen. Sätt inte hemliga värden direkt i programmets argument eller URL.

### Livscykel och fel

Anslutningar skapas först vid användning och återanvänds. Anrop till samma server serialiseras. Serverns tidsgräns, 1–120 sekunder, omfattar anslutning, köväntan och verktygsanrop. Vid timeout eller transportfel rapporteras fel och anslutningen kastas. Anrop spelas aldrig om automatiskt, inte heller efter utgången HTTP-session eller omdirigering.

Ändrade anslutningar eller hemligheter gör att den gamla anslutningen stängs. Lokala serverprocesser och deras barnprocesser tillhör DeckStreams livscykel. Stdio-standardfel sparas inte i appens logg, eftersom det kan innehålla hemligheter.

I virtuellt läge simuleras knappåtgärder, och verklig extern verktygshämtning är spärrad. Använd `--live-io` enbart när du uttryckligen vill prova verkliga externa anrop i den virtuella decken.

## Felsökning

| Problem | Kontroll |
|---|---|
| Agenten kan inte ansluta | Starta appen, aktivera MCP, spara och kopiera aktuell klientinställning. |
| Okänd koppling eller server | Kontrollera id och spara server och koppling före layouten. |
| Ingen verktygslista | Kontrollera transport, körbar fil eller MCP-adress och namngivna hemligheter. |
| Timeout | Kontrollera servern och dess tidsgräns. Läs Status innan ett ändrande anrop körs igen. |
| Sparning nekas | Läs revisionsfelet, JSON-felet eller kravet på håll. Läs om före nytt försök. |

Protokollet och transporterna beskrivs i [MCP-specifikationen](https://modelcontextprotocol.io/specification/latest/basic/transports). Biblioteket kommer från [det officiella Rust-projektet](https://github.com/modelcontextprotocol/rust-sdk).
