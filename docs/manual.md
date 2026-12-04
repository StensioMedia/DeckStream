# DeckStream

Användarmanual för Windows och Elgato Stream Deck XL.

## Kom igång

Packa upp hela Windows-utgåvan på en beständig plats. Avsluta Elgatos app om den använder decken och anslut XL med USB. Dubbelklicka på **Starta DeckStream.cmd** bredvid exe-filen. Programmet öppnar redigeraren och sparar normalt inställningar, ikoner och loggar i `%APPDATA%\DeckStream`.

Den offentliga exe-filen är kodsignerad och tidsstämplad med utgivaren **Stensiö Media Enterprise AB**. Signaturen kan kontrolleras i filens Egenskaper under Digitala signaturer.

```powershell
.\deckstream.exe --open
```

Öppna redigeraren igen via **Öppna redigeraren** i DeckStreams ikon vid klockan. Webbservern lyssnar bara på den egna datorn, normalt `127.0.0.1:47600`. Varje öppning ger en ny engångslänk. En redan inloggad flik fortsätter fungera. Ett andra exemplar av programmet kan inte köras i samma Windows-session.

En egen datakatalog kan väljas med `--data-dir .\mina-inställningar`. Välj samma datakatalog vid varje start och när du installerar autostart. Om det redan finns en syskonmapp `DeckStream-data` bredvid programmets mapp, med en `config.json`, använder startfilen automatiskt den katalogen. Annars används standardkatalogen i AppData. Direktstart av exe-filen kräver fortsatt `--data-dir` för att välja en egen katalog.

### Prova med musen

Avsluta först en eventuell DeckStream-instans via systemfältet. Starta sedan:

```powershell
.\deckstream.exe --virtual --open --data-dir .\DeckStream-prov
```

Den virtuella decken visar samma knappbilder och använder samma knappmotor. Du kan navigera och redigera med musen. Externa åtgärder simuleras, serverpollning är avstängd och provhemligheter sparas i minnet. `--live-io` aktiverar verkliga externa åtgärder och pollning även i virtuellt läge.

### Första inställningarna

Standardlayouten har 32 positioner, åtta kolumner och fyra rader. Överst visas agentsessioner och reserverade platser, därefter agentåtgärder, exempelservrar och mappar. Den övre vänstra knappen i varje mapp går tillbaka. Grå knappar märkta **v2** är reserverade för senare funktioner.

Servernamn, SSH-alias och adresser i en ny installation är exempel. Domäner under `example.invalid` kan inte användas som riktiga servermål. Byt till egna inställningar eller ta bort de statusrutor du inte behöver. Redan sparade installationer behåller sina egna servrar och kommandon.

## Redigera layout och inställningar

1. Öppna **Layout**, välj en sida och klicka på en knapp.
2. Ange glyf eller PNG-ikon, etikett, underrad och färgstil. Välj åtgärd, eventuell hållåtgärd, bekräftelse och statusruta.
3. Välj **Spara ändringar**. Ett felmeddelande visar vad som behöver rättas om layouten är ogiltig.
4. Välj **Visa på decken** för att visa den sparade sidan. **Testtryck** simulerar ett tryck; håll kvar för långtryck. I vanlig Windows-instans kan testet köra en verklig åtgärd.

Dra en knapp till en annan position för att flytta eller byta plats. För att flytta mellan sidor, dra via sidfliken till målpositionen. Knappformulärets **Målsida**, **Målknapp** och **Byt plats** kan också användas. Ta bort länkar till en sida innan sidan tas bort. Sidornas id:n behöver vara unika.

**Exportera layout** sparar sidornas JSON. **Importera layout** läser en sådan fil; matchande servrar, kommando-id:n och ikoner behöver finnas i din installation. **Ångra senaste** återställer det senast säkerhetskopierade filparet. `config.json` och `layout.json` kan också redigeras för hand och läses då om automatiskt. Filerna valideras tillsammans.

Ladda upp egna PNG-filer under **Inställningar**. En ikon får vara högst 1024 × 1024 pixlar. Ange dess filnamn i knappens fält **PNG-filnamn**.

### Håll och bekräftelse

**HÅLL** kräver ett sammanhängande håll, normalt 1,5 sekunder. Ett tidigt släpp avbryter. **HÅLL+2×** kräver dessutom ett andra tryck inom tre sekunder; ett tryck på en annan knapp avbryter väntan. När en knapp har en separat hållåtgärd körs dess vanliga åtgärd först vid ett kort släpp.

SSH-restart/reload/stop och agenttexten `/clear` kräver minst håll. SSH-reboot/shutdown kräver håll och ett andra tryck. Namngivna kommandon följer bekräftelsen i sina inställningar. En sekvens ärver den högsta nivån bland stegen. Bekräftelsekrävande knappar får inte ligga på startsidan.

### Mappar och systemknappar

| Mapp | Standardinnehåll |
|---|---|
| Claude | Sessionsplatser, beslut, agentkommandon och genvägar till Claude. |
| Codex | Start av Codex; övriga standardplatser är reserverade. |
| Brain | Exempel på länk till en tavla. Byt till din egen adress. |
| Servrar | HTTP- och SSH-status samt en undersida med bekräftelsekrävande serveråtgärder. |
| Git | Länk till GitHub och reserverade platser. |
| Skript | Agentteam, psmux-lista, WSL, Python och Resursövervakaren. |
| System | Ljusstyrka, volym, ljud av, play/paus, klocka, inställningar och omladdning. |

Verktyg som Windows Terminal, Claude, Codex, psmux och Python behöver vara installerade för sina respektive kommandon. Ange egna programsökvägar, arbetskataloger och argument under Inställningar. Program och varje argument ligger i separata värden.

**Codex review** öppnar ett separat Windows-fönster och en mappväljare varje gång. Välj en mapp i ett Git-projekt; därefter körs `codex review` där. Resultat och exitkod stannar i fönstret tills du trycker Enter. Avbryt mappväljaren för att lämna försöket.

Volymknapparna använder Windows aktuella standardutgång för multimedia. **Ljud av** växlar utgångens faktiska mute-läge. Play/paus använder Windows medietangent. **Ladda om config** visar grönt med Omladdad när inläsningen lyckas och rött med Läsfel vid fel.

## Åtgärder och statusrutor

| Åtgärdstyp | Funktion |
|---|---|
| `page`, `back`, `home` | Öppna en sida, gå tillbaka eller visa startsidan. |
| `command` | Kör ett id ur listan med lokala kommandon. |
| `mcp` | Anropa en sparad MCP-koppling med verktyg, argument och minsta bekräftelse. |
| `hotkey`, `text` | Skicka tangentkombination eller text till Windows-fönstret med fokus. |
| `pane` | Skicka text eller tangent till den valda agentens psmux-panel. Text kan följas av Enter. |
| `ssh` | Anropa en servers SSH-alias med ett begränsat kommando. |
| `http` | Skicka HTTP(S) med metod, URL, valfri kropp och valfri bearer-hemlighet. |
| `open` | Öppna webbadress eller internt mål som `deckstream:settings`, `deckstream:status` och `deckstream:reload`. |
| `permission`, `select_slot` | Svara på behörighetsfråga eller välj sessionsplats, räknad från 1. |
| `mute`, `brightness` | Pausa larmblinkning i angivet antal minuter eller ändra ljusstyrka. |
| `multi`, `delay` | Kör flera steg i ordning eller vänta ett antal millisekunder. |

| Statusrutetyp | Visning |
|---|---|
| `agent`, `queue` | Agentsession på en plats eller väntande behörighetsfrågor. |
| `http` | HTTP-status och svarstid. Standard är kod 200 och varning över 1500 ms. |
| `ssh_metrics` | Sammanfattning, CPU, minne, disk, felande enheter, apt-uppdateringar, upptid, tjänst eller timer. |
| `cmd` | Första icke-tomma raden från ett lokalt kommando. |
| `clock`, `alarm` | Klocka eller antal felande statusrutor. |

Statuskommandon körs automatiskt och ska vara läsande, tidsbegränsade och möjliga att köra i förgrunden. Standardgränserna för serverresurser är varning från 80 procent och fel från 90 procent. `deck-run` mäter CPU över fem sekunder för att dämpa korta toppar. Mätvärdena uppdateras med det inställda pollningsintervallet.

**Larm** räknar felande rutor i hela layouten. Samma mätning på två knappar kan därför räknas två gånger. Gula varningar räknas inte. **Tysta larm** pausar blinkningen, normalt i 30 minuter; status och mätningar fortsätter att uppdateras.

Under **Status → Pollningsfel** visas de felande mätningarna och deras felmeddelanden. **Kopiera pollningsfel** kopierar den aktuella listan. **Uppdatera** hämtar senaste status. Exakta JSON-fält beskrivs i `docs/schema.md`.

## Claude Code och psmux

Välj **Inställningar → Installera Claude Code-hooks** i en vanlig Windows-instans. DeckStream säkerhetskopierar Claude-inställningarna, uppdaterar sina egna hookposter och behåller övriga inställningar. Installationen använder `CLAUDE_CONFIG_DIR` om den är satt, annars användarprofilens `.claude`.

När de nya hookinställningarna har sparats tar installationen bort en eventuell äldre användarmiljövariabel med namnet `DECKSTREAM_TOKEN`. Nya hookanrop hämtar alltid sin token från Credential Manager. Vid uppgradering kan redan öppna processer ha kvar en ärvd kopia tills de avslutas; en ut- och inloggning rensar alla sådana kopior. Det behövs inte vid en nyinstallation.

Välj **Ta bort Claude Code-hooks** eller kör `deckstream.exe --uninstall-hooks` för att ta bort enbart DeckStreams poster ur Claude-inställningarna. Den gamla filen säkerhetskopieras före ändringen. Starta om Claude efteråt.

Varje hook startar `deckstream.exe`, som hämtar Windows-kontots befintliga token från Credential Manager och skickar händelsen till den lokala DeckStream-instansen. Starta om Claude efter installationen. Installera om hookarna om exe-filen flyttas eller porten ändras. Om DeckStream är stängt lämnar hooken ett tomt svar så att terminalens normala hantering gäller.

### Välj mottagare

Tryck på en sessionsplats för att välja sessionen; den får vit ram. Håll en plats på startsidan för att öppna Claude-mappen. Fristående sessioner och teamledare får platser i skapelseordning. Teammedlemmarnas behörighetsfrågor visas i kön. En ny session vars roll ännu är okänd får en plats när en senare hook bekräftar rollen.

Utan manuellt val används den ledare eller fristående session som senast behövde svar. En session försvinner efter två timmars inaktivitet.

För riktade agentkommandon behöver Claude köras i en psmux-panel, psmux vara aktiverat och panelens identitet vara känd. DeckStream använder sessionsnamn och panel-id för att nå rätt panel även när ett annat Windows-fönster har fokus. Om detta saknas visar knappen **Ingen panel** eller **psmux av** och kommandot spärras.

Paneltext som börjar med `-` spärras med ett felmeddelande innan psmux startas. I psmux 3.4 kan sådan text tolkas som kommandoflaggor och ge fel innehåll i panelen. Begränsningen gäller även egna psmux-mallar.

**+ Claude** öppnar som standard en ny Windows Terminal-flik. Sessionsstatus och behörighetsfrågor fungerar där, men riktade textkommandon kräver en känd psmux-panel.

### Besvara frågor

**Godkänn** och **Neka** gäller den äldsta väntande frågan eller den du valt i kön. Tryck på **Kö** för att bläddra mellan frågor. **Alltid tillåt** kräver ett godtagbart regelförslag; farliga förslag filtreras bort.

Efter normalt 110 sekunder skickas inget beslut och terminalens fråga gäller. Om du svarar i terminalen släcks den väntande frågan när nästa relevanta hook kommer. En behörighetsfråga väcker en dämpad deck.

## Servrar, SSH och hemligheter

Ange server-id, egen HTTP(S)-adress och SSH-alias under **Inställningar**. De medföljande adresserna under `example.invalid` är platshållare. HTTP-kontroller görs från Windows och kan visa en otillgänglig server även när dess egna mätvärden inte kan hämtas.

För SSH-mätvärden, installera det medföljande `deck-run` enligt `docs/server-setup.md`. Använd ett separat konto med forced command och en separat SSH-nyckel. Lägg exakta tjänste- och timernamn i serverns root-ägda `/etc/deck-run/allowed-services`. Särskilda sudoers-regler behövs först om du vill tillåta restart, reload eller reboot.

DeckStream använder Windows inbyggda OpenSSH. Verifiera värdnyckelfingeravtrycket via administratören innan nyckeln sparas i Windows `known_hosts`. Med ett eget alias kan anslutningen provas i en vanlig terminal:

```powershell
ssh -o BatchMode=yes -o ConnectTimeout=5 webb-deck metrics
```

Svaret är JSON med CPU, minne, disk, last, upptid, felande enheter, apt-uppdateringar och tillåtna tjänsters status. En tjänsteruta måste ange tjänstens exakta namn, exempelvis `nginx.service`. En timerruta behöver motsvarande timernamn, exempelvis `rapport.timer`.

### Hjälp för ett dedikerat nyckelpar

**Anslut Brain via SSH** under Inställningar är ett valfritt anslutningsprov för server-id:t `brain`. Hjälpen läser SSH-alias ur den aktuella datakatalogens sparade `config.json` och övervakad tjänst ur dess sparade `layout.json`. Alla SSH-tjänsterutor för servern brain ska använda samma tjänstenamn för detta prov.

Hjälpen använder det redan godkända nyckelparet `ssh\brain\deck` och `ssh\brain\deck.pub` under datakatalogen. Lägg dit nyckelparet separat via en skyddad kanal och kontrollera att den privata filen ägs av ditt Windows-konto och inte är läsbar för andra vanliga användare. Hjälpen skapar eller överför inga nycklar och ändrar inte servern.

Starta DeckStream som vanlig användare. Windows kan be om administratörsgodkännande för att aktivera den lokala tjänsten ssh-agent. Eventuell lösenfras anges direkt till `ssh-add` i det separata fönstret. Hjälpen provar först den dedikerade nyckeln och sedan den konfigurerade standardanslutningen med strikt värdnyckelkontroll. Läs resultatet innan fönstret stängs.

### Hemligheter

Spara en HTTP-hemlighet under ett namn i **Inställningar** och ange namnet på HTTP-knappen. Windows-instansen använder Credential Manager. Sparade värden kan ersättas eller tas bort och visas aldrig som klartext i redigeraren. Lägg inte hemligheter direkt i layoutexporter, kommandorader eller publika konfigurationsfiler.

## MCP

DeckStream kan både erbjuda verktyg åt agenter och anropa externa MCP-verktyg från knappar. I Inställningar finns gruppen **MCP**. Serveråtkomst är av från början; slå på den, spara och kopiera klientinställningen för att ansluta en lokal agent. Agenten kan läsa status och layout, visa en sida, ändra ljusstyrka och spara en validerad layout med revisionskontroll. Den kan inte ändra kommandodefinitioner eller hemligheter och kan inte godkänna sina egna behörighetsfrågor.

För externa verktyg: lägg till en stdio-server eller Streamable HTTP-server, spara och hämta verktygen. Skapa en MCP-koppling med verktygets namn och JSON-argument. Välj sedan **Anropa MCP-verktyg** på en knapp. Kopplingar kräver håll från början. Håll och tryck igen kan väljas för känsliga åtgärder. Ingen bekräftelse ska bara användas när direkt anrop är lämpligt.

Token och API-nycklar anges genom namn på sparade hemligheter. Anrop har tidsgräns och spelas aldrig om automatiskt. **Status → Senaste MCP-resultat** visar senaste textresultat eller fel. Den fullständiga guiden med klientkonfiguration, transportval och felsökning finns i `docs/mcp.md`.

## Byt dator och uppdatera

Avsluta DeckStream före filkopiering. Kopiera `config.json`, `layout.json` och `icons/` från den gamla datakatalogen till den nya. Ta med `factory-appearance-v1.done` om den finns för att behålla det valda utseendet, och `backup.json` om senaste Ångra ska bevaras.

Installera verktyg som dina knappar behöver och kontrollera egna programsökvägar, arbetskataloger och SSH-alias i det nya Windows-kontot. Överför SSH-nycklar separat och skyddat. Lägg in hemligheter igen via Inställningar. Installera Claude-hooks på den nya datorn och starta om Claude. Verifiera läsande servermätningar innan ändrande åtgärder används.

En programuppdatering ersätter exe-filen och de medföljande dokumenten. Dina sparade inställningar i datakatalogen ligger separat. Om exe-sökvägen ändras ska autostart och Claude-hooks installeras om.

## Autostart och felsökning

Aktivera autostart från Inställningar eller kör följande från den plats där programmet ska ligga:

```powershell
.\deckstream.exe --install
```

För en egen datakatalog, lägg till `--data-dir` med dess sökväg. Avsluta DeckStream före avinstallation. `--uninstall` tar bort den schemalagda uppgiften, DeckStreams hookposter, den äldre miljövariabeln samt hook-token och MCP-token i Credential Manager. Egna hemligheter för MCP-klienter sparas. Använd `--uninstall --purge-secrets` om även de ska tas bort. Autostarten gäller ditt Windows-konto. En övervakare startar appen och begränsar återstarter efter fel; två deckstream-processer kan därför synas. **Avsluta DeckStream** i systemfältet avslutar normalt både app och övervakare.

**Status** visar deckanslutning, sessioner, kö, pollningsfel och de senaste åtgärdsraderna. `audit.log` anger tid, knapp, åtgärdstyp och resultat. Programloggar finns i `logs/`, panikinformation i `panic.log` och övervakarens resultat i `supervisor.log` samt `supervisor-child.log` under datakatalogen.

| Symtom | Kontroll |
|---|---|
| Decken är svart | Kontrollera kabel, anslutningsstatus och att Elgatos app är avslutad. Anslut kabeln igen. |
| Första trycket kör inget | Efter vila dämpas decken. Första trycket väcker den och kör ingen åtgärd. |
| Redigeraren öppnas inte | Öppna från systemfältet och kontrollera att den inställda porten är ledig. |
| En serverruta är röd | Kontrollera egna adresser, SSH-alias, värdnyckel och tjänstenamn. Läs Pollningsfel. Exempeladresser ska bytas ut. |
| Sparning eller import nekas | Läs felet om sid-id, referenser eller bekräftelse. Använd Ångra senaste vid behov. |
| Claude försöker starta en tidigare DeckStream-installation | Kör `--uninstall-hooks` med samma `CLAUDE_CONFIG_DIR` som vid installationen och starta om Claude. |
| Agentsession saknas | Starta om Claude efter hookinstallation och kontrollera port, Claude-katalog och sessionsroll. |
| Agentkommando spärras | Välj session och kontrollera att psmux är aktiverat och målpanelen är känd. |
| Windows varnar för exe-filen | Kontrollera signaturens utgivare Stensiö Media Enterprise AB samt nedladdningskälla och SHA-256 mot utgåvans kontrollsummor. |

## Vidare läsning

JSON-schema och tillåtna fält finns i `docs/schema.md`. Serverinstallationen beskrivs i `docs/server-setup.md`, bygge/publicering i `docs/release.md` och MCP i `docs/mcp.md`. Projektets egen kod omfattas av MIT-licensen; typsnitt och beroenden har egna medföljande licenser.
