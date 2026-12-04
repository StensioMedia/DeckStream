# Bygga och publicera en utgåva

DeckStreams egen kod distribueras under MIT. Typsnitt och tredjepartsberoenden behåller sina licenser. Windows-paketet innehåller `LICENSE`, `THIRD-PARTY-NOTICES.txt` och fullständiga licenstexter under `licenses/`.

## Kontroller och paket

Använd Windows x64, Rust stable med MSVC-byggverktygen, PowerShell 7 och Python 3.11 eller senare med ReportLab. För kvalitetskontrollerna behövs även cargo-deny, Bash och ShellCheck. Byggverktygen placerar Cargo-data och temporära filer i projektets `target/`.

```powershell
python -B tools/package-source.py --check
pwsh -NoProfile -File tools/check.ps1
pwsh -NoProfile -File tools/package.ps1
```

Paketeringen kontrollerar de offentliga källfilerna, bygger låsta Rust-beroenden, bygger om PDF-manualen från den kontrollerade texten och skapar:

- `dist/DeckStream-Windows-x64.zip`: program, startfil, användardokumentation och beroendelicenser.
- `dist/DeckStream-Source.zip`: källkod enligt den uttryckliga fillistan i `tools/public_release.py`.
- `dist/SHA256SUMS.txt`: SHA-256 för båda arkiven.

Den offentliga fillistan tar med kod, standardexempel, typsnitt, generiska prov och byggverktyg. Den tar inte med Git-historik, personliga driftverktyg, installationsbevis, skärmbilder från datorn eller lokala granskningsprotokoll. Nya filer måste läggas till uttryckligen. `docs/mcp.md` följer med när den finns.

Integritetskontrollen stoppar kända personliga domäner, kontosökvägar, publika IPv4-adresser och privata nyckelblock. Den ersätter inte en manuell granskning av exporten. PDF:en byggs alltid om vid källexport så att en tidigare lokal manual inte följer med av misstag. Starta ett eget källpaket med `python -B tools/package-source.py`; även det kräver ReportLab.

Prova Windows-arkivet efter uppackning i en ny katalog med en separat datakatalog och virtuellt läge. Kontrollera programstart, redigerare och medföljande dokument. Prova även riktig hårdvara innan utgåvan markeras som hårdvaruverifierad. Kontrollera PDF:ens samtliga sidor efter dokumentändringar.

## Ren offentlig historik

Om arbetsrepot innehåller privat historik ska det förbli lokalt. Att ta bort filer i en ny commit döljer dem inte i äldre commits. Utgå i stället från källarkivet i en ny tom katalog under projektets `target/`, inspektera filerna och initiera ett nytt Git-repo där.

Lägg bara till den offentliga destinationen i det nya repot. Den första offentliga commiten får innehålla exporten, utan äldre grenar, taggar, loggar eller personliga kontaktuppgifter från den lokala historiken. Ange den författaridentitet som ska vara offentlig innan du gör den första commiten. Originalrepot och dess `.git` behöver aldrig skrivas om eller tas bort.

## GitHub

Arbetsflödet **DeckStream checks** kontrollerar Windows-koden, paketeringen och Debian-skriptet, och laddar upp båda arkiven och kontrollsummorna som byggartefakter.

En tagg på formen `v0.2.0` i det rena offentliga repot kör samma kontroller och skapar ett utkast till GitHub-utgåva. Granska utkastets innehåll, version, kända begränsningar och kontrollsummor före publicering. Utkastet är avsiktligt ett granskningsbart sista steg. Det skapar ingen installerare eller kodsignatur.

Från och med den första offentliga utgåvan ska ordinarie ändringar göras i det offentliga repot eller föras över som granskade diffar. Kopiera aldrig `.git` från ett äldre privat repo och använd inte spegelpush från det.
