# Isolerade Windows-prov: syntetiska certifikat och ersatt SignTool, aldrig Azure.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$data = Join-Path $root ('target/test-runs/signing-' + [guid]::NewGuid().ToString('N'))
$priorState = Get-Variable DeckStreamSigningFixture -Scope Global -ErrorAction SilentlyContinue
$global:DeckStreamSigningFixture = [pscustomobject]@{
    Publisher = 'Stensiö Media Enterprise AB'; Status = 'Valid'; Timestamp = $true
    Signer = $true; Type = 'Authenticode'; Root = $root; Data = $data
    Sdk = (Join-Path $data 'signtool.cmd'); AzureCli = (Join-Path $data 'az.cmd')
    Binary = (Join-Path $data 'synthetic.exe'); Cache = (Join-Path $data 'azure')
    Dlib = (Join-Path $data 'synthetic.dll'); Record = (Join-Path $data 'calls.txt')
    Redirect = (Join-Path $data 'redirected-cache')
    AuthCalls = 0; LockedChecks = 0
}
$fixture = $global:DeckStreamSigningFixture
$environmentNames = @('AZURE_CONFIG_DIR','AZURE_CORE_COLLECT_TELEMETRY','AZURE_LOGGING_ENABLE_LOG_FILE',
    'AZURE_EXTENSION_USE_DYNAMIC_INSTALL','AZURE_CORE_ENABLE_BROKER_ON_WINDOWS','TEMP','TMP',
    'DOTNET_CLI_HOME','DOTNET_BUNDLE_EXTRACT_BASE_DIR','DOTNET_CLI_TELEMETRY_OPTOUT',
    'DOTNET_SKIP_FIRST_TIME_EXPERIENCE','PYTHONDONTWRITEBYTECODE','PATH')
$testNames = @('GITHUB_ACTIONS','DECKSTREAM_SIGN_TEST_MODE','DECKSTREAM_SIGN_TEST_RECORD',
    'DECKSTREAM_SIGN_TEST_CACHE','DECKSTREAM_SIGN_TEST_TEMP')
$original = @{}
foreach ($name in ($environmentNames + $testNames)) {
    $original[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
}

function Get-AuthenticodeSignature {
    param([string]$LiteralPath)
    $state = $global:DeckStreamSigningFixture
    $state.AuthCalls++
    $writer = $null
    $blocked = $false
    try { $writer = [IO.File]::Open($LiteralPath, 'Open', 'Write', 'ReadWrite') }
    catch [IO.IOException] { $blocked = $true }
    finally { if ($writer) { $writer.Dispose() } }
    if (!$blocked) { throw 'Signaturkontrollen höll inte filen låst mot skrivning.' }
    $state.LockedChecks++
    $certificate = [pscustomobject]@{Name=$state.Publisher}
    $certificate | Add-Member ScriptMethod GetNameInfo { param($kind,$issuer) $this.Name }
    [pscustomobject]@{
        SignatureType = $state.Type; Status = $state.Status
        TimeStamperCertificate = $(if ($state.Timestamp) { $certificate } else { $null })
        SignerCertificate = $(if ($state.Signer) { $certificate } else { $null })
    }
}

function Get-ChildItem {
    [CmdletBinding()]param([string]$Path,[string]$LiteralPath,[switch]$Force,[switch]$Recurse)
    if ($Path -like '*Windows Kits*signtool.exe') {
        return [pscustomobject]@{
            FullName=$global:DeckStreamSigningFixture.Sdk; Directory=@{Parent=@{Name='10.0.26100.0'}}
        }
    }
    Microsoft.PowerShell.Management\Get-ChildItem @PSBoundParameters
}

function Get-Command {
    [CmdletBinding()]param([string]$Name)
    if ($Name -eq 'az.cmd') {
        return [pscustomobject]@{Source=$global:DeckStreamSigningFixture.AzureCli}
    }
    Microsoft.PowerShell.Core\Get-Command @PSBoundParameters
}

function Get-Item {
    [CmdletBinding()]param([string]$LiteralPath,[switch]$Force)
    if ($LiteralPath -eq $global:DeckStreamSigningFixture.Redirect) {
        return [pscustomobject]@{Attributes=[IO.FileAttributes]::ReparsePoint}
    }
    Microsoft.PowerShell.Management\Get-Item @PSBoundParameters
}

function Assert-Failure([scriptblock]$Action, [string]$Pattern) {
    try { & $Action } catch {
        if ($_.Exception.Message -notmatch $Pattern) { throw }
        return
    }
    throw "Felvägen avvisades inte: $Pattern"
}

function Assert-Environment([hashtable]$Expected) {
    foreach ($name in $Expected.Keys) {
        if ([Environment]::GetEnvironmentVariable($name, 'Process') -cne $Expected[$name]) {
            throw "Miljön återställdes inte: $name"
        }
    }
}

function Invoke-SigningProbe([string]$Mode, [string[]]$Stages, [string]$Failure) {
    Remove-Item -LiteralPath $fixture.Record -ErrorAction SilentlyContinue
    $env:DECKSTREAM_SIGN_TEST_MODE = $Mode
    $before = @{}
    foreach ($name in $environmentNames) {
        $before[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
    }
    if ($Failure) { Assert-Failure { & "$root/tools/sign.ps1" @parameters } $Failure }
    else { & "$root/tools/sign.ps1" @parameters }
    Assert-Environment $before
    $actual = @(Get-Content -LiteralPath $fixture.Record)
    if (($actual -join ',') -cne ($Stages -join ',')) {
        throw 'Fel antal signerings- eller verifieringsanrop.'
    }
}

try {
    New-Item -ItemType Directory -Force $fixture.Cache | Out-Null
    [IO.File]::WriteAllText((Join-Path $fixture.Cache 'msal_token_cache.bin'), 'synthetic-not-a-token')
    [IO.File]::WriteAllText($fixture.Dlib, 'synthetic-not-a-library')
    [IO.File]::WriteAllText($fixture.Binary, 'synthetic-not-an-executable')
    [IO.File]::WriteAllText($fixture.AzureCli, "@exit /b 99`r`n")
    @'
@echo off
if not "%AZURE_CONFIG_DIR%"=="%DECKSTREAM_SIGN_TEST_CACHE%" exit /b 41
if not "%TEMP%"=="%DECKSTREAM_SIGN_TEST_TEMP%" exit /b 42
if not "%DOTNET_CLI_HOME%"=="%DECKSTREAM_SIGN_TEST_TEMP%" exit /b 43
if not "%AZURE_CORE_COLLECT_TELEMETRY%"=="false" exit /b 44
if not "%AZURE_LOGGING_ENABLE_LOG_FILE%"=="false" exit /b 45
echo %1>>"%DECKSTREAM_SIGN_TEST_RECORD%"
if "%DECKSTREAM_SIGN_TEST_MODE%"=="sign-fail" if "%1"=="sign" exit /b 1
if "%DECKSTREAM_SIGN_TEST_MODE%"=="verify-fail" if "%1"=="verify" exit /b 2
exit /b 0
'@ | Set-Content -LiteralPath $fixture.Sdk -Encoding ascii
    $parameters = @{File=$fixture.Binary; SigningMetadata="$root/tools/artifact-signing.json"
        AzureConfigDirectory=$fixture.Cache; Dlib=$fixture.Dlib}
    & "$root/tools/check-signature.ps1" -File $fixture.Binary
    $digest = (Get-FileHash -LiteralPath $fixture.Binary -Algorithm SHA256).Hash
    & "$root/tools/check-signature.ps1" -File $fixture.Binary -ExpectedSHA256 $digest
    $authCalls = $fixture.AuthCalls
    $originalBytes = [IO.File]::ReadAllBytes($fixture.Binary)
    [IO.File]::WriteAllText($fixture.Binary, 'different file between snapshot and verification')
    try {
        Assert-Failure { & "$root/tools/check-signature.ps1" -File $fixture.Binary -ExpectedSHA256 $digest } 'SHA-256'
    } finally { [IO.File]::WriteAllBytes($fixture.Binary, $originalBytes) }
    if ($fixture.AuthCalls -ne $authCalls) { throw 'Fel hash nådde signaturkontrollen.' }
    foreach ($case in @(@('Publisher','Other publisher'), @('Timestamp',$false),
            @('Status','HashMismatch'), @('Signer',$false), @('Type','Catalog'))) {
        $old = $fixture.($case[0])
        $fixture.($case[0]) = $case[1]
        Assert-Failure { & "$root/tools/check-signature.ps1" -File $fixture.Binary } 'Ogiltig signatur'
        $fixture.($case[0]) = $old
    }
    $env:GITHUB_ACTIONS = 'true'
    Assert-Failure { & "$root/tools/sign.ps1" @parameters } 'Signering görs lokalt'
    $env:GITHUB_ACTIONS = 'false'
    $env:DECKSTREAM_SIGN_TEST_RECORD = $fixture.Record
    $env:DECKSTREAM_SIGN_TEST_CACHE = $fixture.Cache
    $env:DECKSTREAM_SIGN_TEST_TEMP = Join-Path $root 'target/signing/tmp'
    [Environment]::SetEnvironmentVariable('AZURE_CORE_COLLECT_TELEMETRY', [NullString]::Value, 'Process')
    Invoke-SigningProbe 'success' @('sign','verify') ''
    Push-Location $data
    try {
        $parameters.File = 'synthetic.exe'
        Invoke-SigningProbe 'success' @('sign','verify') ''
    } finally { Pop-Location }
    $parameters.File = $fixture.Binary
    Invoke-SigningProbe 'sign-fail' @('sign') 'Signeringen misslyckades'
    Invoke-SigningProbe 'verify-fail' @('sign','verify') 'Signaturen kunde inte verifieras'
    $fixture.Timestamp = $false
    Invoke-SigningProbe 'success' @('sign','verify') 'Ogiltig signatur'
    $fixture.Timestamp = $true
    $parameters.File = Join-Path $root 'outside-target.exe'
    Assert-Failure { & "$root/tools/sign.ps1" @parameters } 'måste ligga under'
    $parameters.File = $fixture.Binary
    $parameters.AzureConfigDirectory = Join-Path $data 'missing-cache'
    Assert-Failure { & "$root/tools/sign.ps1" @parameters } 'Förbered en separat Azure CLI-cache'
    $parameters.AzureConfigDirectory = $fixture.Cache
    # Ersatt ReparsePoint-attribut gör provet oberoende av junctionbehörighet.
    New-Item -ItemType Directory -Path $fixture.Redirect | Out-Null
    $parameters.AzureConfigDirectory = $fixture.Redirect
    Assert-Failure { & "$root/tools/sign.ps1" @parameters } 'Omdirigerade sökvägar'
    $parameters.AzureConfigDirectory = $fixture.Cache
    $unsafe = Join-Path $data 'unsafe-metadata.json'
    [IO.File]::WriteAllText($unsafe, '{"Endpoint":"https://example.invalid","CodeSigningAccountName":"test","CertificateProfileName":"test"}')
    $parameters.SigningMetadata = $unsafe
    Assert-Failure { & "$root/tools/sign.ps1" @parameters } 'enbart tillåter AzureCliCredential'
} finally {
    foreach ($name in $original.Keys) {
        $value = if ($null -eq $original[$name]) { [NullString]::Value } else { $original[$name] }
        [Environment]::SetEnvironmentVariable($name, $value, 'Process')
    }
    if ($priorState) { $global:DeckStreamSigningFixture = $priorState.Value }
    else { Remove-Variable DeckStreamSigningFixture -Scope Global }
}
Assert-Environment $original
if ($fixture.LockedChecks -ne $fixture.AuthCalls) { throw 'En signaturkontroll saknade fillås.' }
Write-Host 'Signeringsproven godkända. Bara syntetiska certifikat och ersatta verktyg användes.'
