# Layout och inställningar

DeckStream läser två UTF-8-filer, `layout.json` och `config.json`. Sidor, kommandon och servrar kopplas samman med id:n. Båda dokumenten valideras tillsammans när en ändring sparas eller laddas om.

## Sidor och knappar

```json
{
  "home": "hem",
  "pages": [
    {"id": "hem", "name": "Hem", "keys": {
      "0": {"glyph": "CC", "label": "Claude", "style": "claude", "action": {"type": "page", "id": "claude"}}
    }},
    {"id": "claude", "name": "Claude", "keys": {
      "0": {"glyph": "←", "label": "Tillbaka", "style": "nav", "action": {"type": "back"}}
    }}
  ]
}
```

Varje sida behöver ett unikt `id` och ett `name`. Startsidan väljs med `home`. `keys` är ett objekt där `"0"` betyder översta vänstra knappen och `"31"` nedersta högra. En knapp kan utelämnas för att lämna positionen tom.

| Knappfält | Betydelse |
|---|---|
| `glyph`, `label`, `sub` | Glyf med upp till fem tecken, etikett och underrad. Förvalet är tom text. |
| `style` | `ok`, `work`, `wait`, `ask`, `err`, `idle`, `claude`, `codex`, `brain`, `srv`, `git`, `skript`, `sys`, `nav` eller `v2`. Förvalet är `idle`. |
| `icon` | Valfritt PNG-filnamn i `icons/`, exempelvis `claude.png`. |
| `action`, `hold_action` | Valfri åtgärd för tryck respektive håll. |
| `confirm` | `none` (förval), `hold` eller `hold2`. |
| `tile`, `v2` | Valfri statusruta. `v2: true` visar knappen som inaktiv. |

På Hem och Claude visas Godkänn med en grön bock och Neka med ett rött kryss. Båda lyser svagare när kön är tom. Alltid tillåt visas med en grön stjärna när den valda frågan har ett säkert förslag. Statusrutorna byter färg efter sitt aktuella tillstånd.

Flera glyfer har inbyggda ikoner, till exempel `📁` för en mapp, `▥` för en server, `🔔` för larm och `🔇` för ljud av. Ikonerna följer knappens färg både på decken och i redigeraren. En egen PNG har företräde.

## Åtgärder

Välj typ med `type`. Alla fält som visas i tabellen är obligatoriska om inget förval eller valfritt fält anges.

| Typ | Fält |
|---|---|
| `page` | `id` för en befintlig sida. |
| `back`, `home` | Inga ytterligare fält. |
| `command` | `id` ur `config.commands`. |
| `mcp` | `id` ur `config.mcp.bindings`. Använder kopplingens minsta bekräftelse. |
| `hotkey` | `keys`, en lista med tangentnamn som trycks tillsammans, exempelvis `["Ctrl","C"]`. |
| `text` | `text`, strängen att skriva. |
| `pane` | En av `text` och `key`. För text kan `enter: true` skicka Enter efteråt. Förvalet är false. Åtgärden kräver aktiverat psmux och en känd målpanel. Text som börjar med `-` spärras före processstart eftersom psmux 3.4 kan tolka den som kommandoflaggor. |
| `ssh` | `server` ur `config.servers` och `command`, exempelvis `restart nginx`. |
| `http` | `url`, valfri `method` (GET, HEAD, POST, PUT, PATCH, DELETE eller OPTIONS, förval GET), valfri `body` som text och valfritt namn på en hemlighet i `secret`. |
| `open` | `target`, en HTTP(S)-adress eller `deckstream:settings`, `deckstream:status`, `deckstream:reload`. |
| `permission` | `decision` är `allow`, `deny` eller `always`. |
| `select_slot` | `slot`, ett heltal från 1. |
| `mute` | `minutes`, antal minuter att tysta larm. |
| `brightness` | `delta`, en ändring i procentenheter mellan −100 och 100. |
| `multi` | `steps`, åtgärder i körordning. |
| `delay` | `ms`, fördröjning i millisekunder. |

Bekräftelsen för `ssh restart/reload/stop`, `pane` eller `text` med `/clear` är minst `hold`. För `ssh reboot/shutdown` krävs `hold2`. Ett namngivet kommando använder sin nivå i config. En sekvens tar den högsta nivån i sina steg. Samma regler gäller en hållåtgärd. En knapp vars ordinarie tryck redan kräver håll behöver en separat knapp för en alternativ hållåtgärd. Knappar med bekräftelse hör hemma på undersidor. Serverskriptets tillåtna kommandon framgår av installationsguiden.

## Statusrutor

| Typ | Fält |
|---|---|
| `agent` | `slot`, ett heltal från 1. |
| `queue`, `alarm`, `clock` | Inga ytterligare fält. |
| `http` | `server`, valfri förväntad statuskod `expect` (200) och varningstid `warn_ms` (1500). |
| `ssh_metrics` | `server` och `show`. Välj `summary`, `cpu`, `mem`, `disk`, `failed`, `apt`, `uptime`, `service` eller `timer`. Ange `name` för tjänst eller timer. |
| `cmd` | `id` ur `config.commands`. Kommandot ska kunna köras i förgrunden utan bekräftelse eftersom rutan hämtar status automatiskt. |

## Konfiguration

Utelämnade konfigurationsfält får förvalen nedan. Installerade exempelfiler tillför servrar och kommandon från standardlayouten.

| Fält | Förval och innehåll |
|---|---|
| `port` | 47600, lokal TCP-port. |
| `brightness`, `dim_brightness`, `dim_after_s` | 70 %, 15 %, 600 sekunder. |
| `hold_ms`, `double_window_ms` | 1500 respektive 3000 millisekunder. |
| `permission_timeout_s` | 110 sekunder. Kan förkortas till minst 1 sekund. |
| `pane_env` | `TMUX_PANE`. |
| `psmux` | `enabled` (true). `send_text`, `send_key`, `focus` är listor med program följt av argument. Hela argument ersätts vid `{pane}`, `{text}` och `{key}`. Exempelvis blir `{pane}` för panel `%1` i sessionen `arbete` till `=arbete:.%1`. Ett serverlokalt id kräver sessionsnamnet från hooken. |
| `ssh` | `executable` är `ssh.exe`, `connect_timeout_s` är 5 och `timeout_s` är 10. |
| `servers` | Objekt per id med `ssh_alias` och `url`. Exempel: `{"webb":{"ssh_alias":"webb-deck","url":"https://example.org"}}`. |
| `thresholds` | `warn` är 80 och `error` är 90 procent. |
| `poll_s` | `http`, `ssh_metrics` och `cmd`, vardera 30 sekunder. |
| `commands` | Objekt per id med `run` (program och argument som stränglista), valfri `cwd`, `detached` (false), `timeout_s` (30), `confirm` (none) och `label` (tom text). |
| `dangerous_always_patterns` | Textmönster som spärrar Alltid tillåt, exempelvis radering, fjärrkommandon och tvångspush. Redigeras i Inställningar. |
| `mcp` | `enabled` (false) styr agenternas serveråtkomst. `servers` definierar externa anslutningar och `bindings` sparade verktygskopplingar. |

### MCP-konfiguration

En extern MCP-server har `transport` (`stdio` eller `http`) och `timeout_s` (30, tillåtet 1–120). Stdio använder `command` som argumentlista, valfri `cwd` och `env_secrets`, ett objekt med miljövariabelnamn → namn på sparad hemlighet. HTTP använder `url` och valfri `secret` som namnger en Bearer-hemlighet. Dubbla server-, kopplings- och miljövariabel-id:n nekas.

En post i `mcp.bindings` har `server`, `tool`, `arguments` (JSON-objekt, högst 1 MB) och `confirm` (`hold` som förval). Knappåtgärden `{"type":"mcp","id":"min-koppling"}` använder kopplingens minsta bekräftelse; en sekvens ärver den högsta nivån. En MCP-koppling med bekräftelse får inte ligga på Hem. Se [MCP-guiden](mcp.md) för anslutningar och livscykel.
