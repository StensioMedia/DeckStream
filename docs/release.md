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

### Signera och ladda upp en kandidat

På Anders dator behövs Windows SDK:s x64-version av SignTool, en Azure-inloggning med signeringsrätt och Azure Artifact Signing-klientens `Azure.CodeSigning.Dlib.dll` under `%USERPROFILE%/artifact-signing/client/bin/x64/`. Filen `tools/artifact-signing.json` innehåller endpoint, konto och certifikatprofil. Ange en annan metadatafil med samma format om profilen flyttas.

Bygg från den granskade release-commiten på main. Den lokala paketeringen signerar en separat kopia av exe-filen med SHA-256 och en tidsstämpel och verifierar utgivaren innan ZIP-filer och kontrollsummor skapas.

```powershell
pwsh -NoProfile -File tools/package.ps1 -SigningMetadata tools/artifact-signing.json
pwsh -NoProfile -File tools/check-release.ps1 -Directory dist -Version 0.3.0
```

Prova även hårdvaran. Skapa och pusha versions-taggen själv när den ska släppas. Skapa ett GitHub-utkast för den befintliga taggen och ladda upp alla tre filer från samma signeringskörning:

```powershell
gh release create v0.3.0 --verify-tag --draft --title "DeckStream v0.3.0" --generate-notes dist/DeckStream-Windows-x64.zip dist/DeckStream-Source.zip dist/SHA256SUMS.txt
```

### Verifiera och publicera

Starta **Verify and publish signed draft** manuellt från **main** i GitHub Actions först när kandidatfilerna får laddas ned. Under överlämningen sparas de tre kandidatfilerna som en Actions-artefakt i en dag. I det publika repot kan alla inloggade GitHub-användare med läsbehörighet ladda ned den så fort den har laddats upp, även medan utgåvan fortfarande är ett utkast eller om verifieringen senare misslyckas. [GitHubs dokumentation om nedladdning av arbetsflödesartefakter](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/download-workflow-artifacts)

Arbetsflödet kör projektkontrollerna och kräver en redan befintlig tagg för exakt den granskade revisionen. Hämtningsjobbet läser utkastet med den skrivbehörighet GitHub kräver för utkast och jämför GitHubs SHA-256 med de nedladdade filerna. Verifieringsjobbet har läsbehörighet och kontrollerar det överförda manifestets och båda arkivens SHA-256. Det hämtar ut den signerade exe-filen i en separat mapp, verifierar Authenticode, utgivare och tidsstämpel, kontrollerar `--version` och kör ett tidsbegränsat startprov med `--virtual --headless` och en tom datakatalog.

Ett separat publiceringsjobb kontrollerar taggen, utkastets id och samtliga filers id och SHA-256 igen innan det publicerar. Om utkast, tagg eller filer ändras behövs en ny verifiering. En saknad, osignerad eller felaktigt signerad kandidat stoppas. Den vanliga paketeringskontrollen i CI fortsätter att skapa byggartefakter utan signeringsuppgifter.

Från och med den första offentliga utgåvan ska ordinarie ändringar göras i det offentliga repot eller föras över som granskade diffar. Kopiera aldrig `.git` från ett äldre privat repo och använd inte spegelpush från det.
