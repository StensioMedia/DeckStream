# Serverövervakning med deck-run

DeckStream använder Windows OpenSSH och dina SSH-alias. Lägg egna serveradresser under **Inställningar → Servrar**. HTTP-kontroller kräver ingen serverinstallation.

`server-scripts/deck-run` är ett frivilligt, begränsat SSH-kommando för Debian med systemd. Det behöver Bash, jq, procps och systemd. Installera och granska det som serveradministratör. Börja med läsåtkomst och lägg till rättigheter för omstart först när du vill använda sådana knappar.

## Läsande anslutning

1. Skapa ett separat systemkonto `deck` med hemkatalog och Bash som skal. Inaktivera lösenordsinloggning. Använd en separat SSH-nyckel från klienten.
2. Kopiera `deck-run` till `/usr/local/bin/deck-run`, med ägare `root:root` och rättigheter `0755`.
3. Skapa `/etc/deck-run/allowed-services`, ägd av root och med rättigheter `0644`. Lägg ett exakt systemd-namn per rad, exempelvis `nginx.service` eller `rapport.timer`. Kontot `deck` får inte kunna ändra filen eller skriptet.
4. Lägg den publika nyckeln i kontots `~/.ssh/authorized_keys` med följande prefix:

```text
restrict,command="/usr/local/bin/deck-run" ssh-ed25519 DIN_PUBLIKA_NYCKEL
```

Sätt `~/.ssh` till `0700` och `authorized_keys` till `0600`, ägda av `deck`. Kopiera aldrig den privata nyckeln till servern eller projektet.

Ange servern och nyckeln i klientens SSH-konfiguration, exempelvis under aliaset `webb-deck`. Verifiera serverns värdnyckelfingeravtryck med administratören innan det sparas. Prova sedan från Windows:

```powershell
ssh -o BatchMode=yes -o ConnectTimeout=5 webb-deck metrics
```

Svaret är JSON med CPU, minne, disk, last, upptid, felande enheter, antal apt-uppdateringar och tillåtna tjänsters status. CPU-provet tar fem sekunder. Ange `webb-deck` som SSH-alias i DeckStream och välj motsvarande tjänste- eller timernamn i statusrutan.

## Valfria ändrande kommandon

`deck-run` accepterar bara `metrics`, `restart <tjänst>`, `reload <tjänst>` och `reboot`. Tjänsten måste finnas i tillåtelselistan. Övriga kommandon nekas och loggas i syslog. Omstarter kräver dessutom uttryckliga sudoers-regler.

Redigera med `visudo -f /etc/sudoers.d/deck-run` och tillåt bara de exakta kommandon som behövs, exempelvis:

```sudoers
deck ALL=(root) NOPASSWD: /usr/bin/systemctl restart nginx.service, /usr/bin/systemctl reload nginx.service
```

En separat regel för `/usr/bin/systemctl reboot` behövs om hela servern ska kunna startas om. Använd aldrig jokertecken eller en allmän `NOPASSWD: ALL`-regel. Sätt sudoers-filen till `0440` med ägare root och validera med `visudo -cf /etc/sudoers.d/deck-run`.

DeckStreams knappar för restart/reload kräver hålltryck. Reboot kräver håll och ett andra tryck. Prova först läsande mätvärden; gör ett eventuellt omstartsprov under ett planerat underhåll.
