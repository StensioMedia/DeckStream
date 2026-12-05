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

## Lokal signering före publicering

CI-bygget är ett osignerat mellanresultat. En offentlig Windows-utgåva måste ha en giltig Authenticode-signatur, tidsstämpel och exakt utgivare **Stensiö Media Enterprise AB**. Signering sker lokalt med det befintliga Azure Artifact Signing-kontot; GitHub behöver inga signeringshemligheter eller nya Azure-roller.

Signeringsdatorn behöver Windows SDK:s x64-version av SignTool, .NET 8 och Artifact Signing-klientens x64-Dlib. Verktygen läses från sin befintliga installation. `tools/artifact-signing.json` innehåller offentlig kontometadata och begränsar autentiseringen till Azure CLI. Certifikatets privata nyckel hanteras av Azure-tjänsten. [Microsofts integrationsanvisning](https://learn.microsoft.com/en-us/azure/artifact-signing/how-to-signing-integrations) beskriver verktyg, autentisering och tidsstämpling.

Förbered en separat lokal Azure-cache under projektets `target/`. Kopiera bara aktuella cachefiler från den redan inloggade profilens `.azure`; visa aldrig innehållet och lägg aldrig cachen i ett arkiv eller Git. Följande läser originalet och skriver endast projektkopian:

```powershell
$cache = Join-Path $PWD 'target/signing/azure'
New-Item -ItemType Directory -Force $cache | Out-Null
$acl = [Security.AccessControl.DirectorySecurity]::new()
$acl.SetAccessRuleProtection($true, $false)
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User
$acl.SetOwner($sid)
foreach ($owner in $sid.Value,'S-1-5-18','S-1-5-32-544') {
    $acl.AddAccessRule([Security.AccessControl.FileSystemAccessRule]::new(
        [Security.Principal.SecurityIdentifier]::new($owner),
        'FullControl','ContainerInherit,ObjectInherit','None','Allow'))
}
Set-Acl -LiteralPath $cache -AclObject $acl
foreach ($name in 'azureProfile.json','msal_token_cache.bin','msal_http_cache.bin','clouds.config') {
    $source = Join-Path $env:USERPROFILE ".azure/$name"
    if (Test-Path -LiteralPath $source) { Copy-Item -LiteralPath $source -Destination $cache }
}
```

Begränsa projektcachens åtkomst till det egna Windows-kontot, SYSTEM och Administratörer innan några inloggningsfiler kopieras. Återanvänd aldrig en cachekatalog som tillhör en pågående signering. Ta bort projektkopian när signeringen och verifieringen är klara; originalprofilen ska ligga kvar orörd.

Kör detta bara när projektcachen inte används av en annan signering; kopiera inte tillbaka den efteråt. `tools/sign.ps1` kräver projektcachen och en stagingfil under `target/`, avvisar omdirigerade sökvägar, styr `AZURE_CONFIG_DIR`, temporära filer och .NET-cache till `target/signing/` och återställer miljövariablerna efteråt. Azure CLI:s telemetri, filbaserade loggning och automatiska tilläggsinstallation stängs av för körningen. [Azure CLI:s dokumentation](https://learn.microsoft.com/en-us/cli/azure/azure-cli-configuration) beskriver hur konfigurations- och loggsökvägar styrs. Windows egen certifikatvalidering följer operativsystemets cachehantering.

Hämta artefakten från den godkända CI-körningen och kontrollera dess SHA-256, källcommit och version. Bevara originalet och kopiera `deckstream.exe` till exempelvis `target/signing/deckstream.exe`. Använd samma granskade källor, manual och beroendelicenser vid paketeringen. Signera och verifiera stagingkopian:

```powershell
pwsh -NoProfile -File tools/sign.ps1 -File target/signing/deckstream.exe -SigningMetadata tools/artifact-signing.json
pwsh -NoProfile -File tools/check-signature.ps1 -File target/signing/deckstream.exe
```

Skriptet kräver lyckad SignTool-verifiering samt giltig Authenticode-signatur, tidsstämpel och rätt utgivare. En misslyckad signering får inte publiceras. Om projektcachen behöver ny inloggning ska den hanteras separat med `AZURE_CONFIG_DIR` satt till projektcachen; skriptet faller inte tillbaka till andra identiteter och ändrar inga Azure-resurser.

Förbered `dist/DeckStream-Source.zip` från exakt samma granskade källor. Om dokumentationen ändrats måste källexporten och PDF-granskningen vara klara först. Paketera sedan utan att bygga om EXE eller PDF:

```powershell
pwsh -NoProfile -File tools/package.ps1 -SignedBinary target/signing/deckstream.exe
```

Detta läge kräver signaturen, kontrollerar att källarkivet exakt motsvarar arbetskopians offentliga filer och lägger de verifierade EXE-byten i Windows-arkivet. Beroendelicenserna hämtas från samma låsta Windows-metadata som vid det ursprungliga bygget. Kontrollsummorna skapas sist. Ett vanligt `tools/package.ps1` bygger fortfarande ett osignerat CI-paket; det får inte användas som publiceringspaket.

Kontrollera det färdiga paketet med `python -B tools/verify-release.py dist --tag v0.3.0`. Detta verifierar kontrollsummor, arkivgränser, källcommitens filer, dokument, statisk C-runtime, signatur, tidsstämpel, utgivare, programversion och start i virtuellt läge. Lokal kontroll på en dator där DeckStream redan körs kan använda `--skip-smoke`, som fortfarande kontrollerar versionen; publiceringsflödet kör alltid startprovet på en egen Windows-maskin. Bygg eller modifiera aldrig en signerad EXE efteråt.

## Ren offentlig historik

Om arbetsrepot innehåller privat historik ska det förbli lokalt. Att ta bort filer i en ny commit döljer dem inte i äldre commits. Utgå i stället från källarkivet i en ny tom katalog under projektets `target/`, inspektera filerna och initiera ett nytt Git-repo där.

Lägg bara till den offentliga destinationen i det nya repot. Den första offentliga commiten får innehålla exporten, utan äldre grenar, taggar, loggar eller personliga kontaktuppgifter från den lokala historiken. Ange den författaridentitet som ska vara offentlig innan du gör den första commiten. Originalrepot och dess `.git` behöver aldrig skrivas om eller tas bort.

## GitHub

Arbetsflödet **DeckStream checks** kontrollerar Windows-koden, paketeringen och Debian-skriptet, och laddar upp båda arkiven och kontrollsummorna som byggartefakter.

Skapa taggen `v0.3.0` för den granskade offentliga commiten på main. Ladda upp endast de lokalt signerade och verifierade paketen samt kontrollsummorna till ett utkast för taggen. Kör därefter **Verify and publish signed draft** manuellt från main. Taggen måste avse exakt samma commit som arbetsflödet.

Flödet kör kvalitetskontrollerna, hämtar utkastets tre filer och jämför dem med GitHubs SHA-256. Ett separat jobb med läsbehörighet hämtar exakt samma Actions-artefakt och verifierar arkivgränser, källcommitens filer, dokument, signatur, tidsstämpel, utgivare, programversion och start. Publiceringsjobbet kontrollerar tagg, utkast-ID, fil-ID:n och kontrollsummor igen innan utkastet blir den senaste stabila utgåvan. Osignerade CI-artefakter publiceras aldrig automatiskt.

Under överlämningen sparas kandidatfilerna som en Actions-artefakt i en dag. I ett offentligt repo kan inloggade GitHub-användare med läsbehörighet hämta den redan före publiceringen. Starta därför flödet först när de lokalt verifierade kandidatfilerna får laddas ned. [GitHubs dokumentation om artefakter](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/download-workflow-artifacts). Arbetsflödet skapar ingen installerare.

Från och med den första offentliga utgåvan ska ordinarie ändringar göras i det offentliga repot eller föras över som granskade diffar. Kopiera aldrig `.git` från ett äldre privat repo och använd inte spegelpush från det.
