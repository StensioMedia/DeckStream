# Signera endast en stagingkopia; bygg aldrig om filen efter signering.
param(
    [Parameter(Mandatory)][string]$File,
    [Parameter(Mandatory)][string]$SigningMetadata,
    [string]$AzureConfigDirectory,
    [string]$Dlib
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$target = [IO.Path]::GetFullPath((Join-Path $root 'target'))

function Get-StagingPath([string]$Path) {
    $full = [IO.Path]::GetFullPath($Path, $PWD.ProviderPath)
    if (!$full.StartsWith($target + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) {
        throw 'Signeringsfiler och Azure-cache måste ligga under projektets target/.'
    }
    $cursor = $full
    while ($cursor) {
        if ((Test-Path -LiteralPath $cursor) -and
            ((Get-Item -LiteralPath $cursor -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'Omdirigerade sökvägar tillåts inte vid signering.'
        }
        $cursor = Split-Path $cursor -Parent
    }
    return $full
}

function Assert-CliOnlyMetadata([string]$Path) {
    $metadata = Get-Content -LiteralPath $Path -Raw | ConvertFrom-Json
    $required = @('EnvironmentCredential', 'ManagedIdentityCredential', 'WorkloadIdentityCredential',
        'SharedTokenCacheCredential', 'VisualStudioCredential', 'VisualStudioCodeCredential',
        'AzurePowerShellCredential', 'AzureDeveloperCliCredential', 'InteractiveBrowserCredential')
    if (!$metadata.Endpoint -or !$metadata.CodeSigningAccountName -or !$metadata.CertificateProfileName -or
        'AzureCliCredential' -in $metadata.ExcludeCredentials) { throw 'Ogiltig signeringsmetadata.' }
    foreach ($credential in $required) {
        if ($credential -cnotin $metadata.ExcludeCredentials) {
            throw 'Signeringen kräver metadata som enbart tillåter AzureCliCredential.'
        }
    }
}

if ($env:GITHUB_ACTIONS -eq 'true') { throw 'Signering görs lokalt på utgivarens dator.' }
$File = Get-StagingPath $File
if (!(Test-Path -LiteralPath $File -PathType Leaf)) { throw 'Stagingfilen saknas.' }
if (!$AzureConfigDirectory) { $AzureConfigDirectory = Join-Path $target 'signing/azure' }
$AzureConfigDirectory = Get-StagingPath $AzureConfigDirectory
if (!(Test-Path -LiteralPath (Join-Path $AzureConfigDirectory 'msal_token_cache.bin') -PathType Leaf)) {
    throw 'Förbered en separat Azure CLI-cache i target/signing/azure enligt docs/release.md.'
}
Get-ChildItem -LiteralPath $AzureConfigDirectory -Force -Recurse | ForEach-Object {
    if ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw 'Azure-cache får inte innehålla omdirigerade filer eller kataloger.'
    }
}
$metadata = (Resolve-Path -LiteralPath $SigningMetadata).Path
Assert-CliOnlyMetadata $metadata
$tool = Get-ChildItem "${env:ProgramFiles(x86)}/Windows Kits/10/bin/10.*/x64/signtool.exe" |
    Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (!$tool) { throw 'Windows SDK med signtool.exe för x64 saknas.' }
if (!$Dlib) { $Dlib = Join-Path $env:USERPROFILE 'artifact-signing/client/bin/x64/Azure.CodeSigning.Dlib.dll' }
if (!(Test-Path -LiteralPath $Dlib -PathType Leaf)) { throw 'Azure Artifact Signing-klienten för x64 saknas.' }
$azureCli = (Get-Command az.cmd -ErrorAction Stop).Source
$scratch = Get-StagingPath (Join-Path $target 'signing/tmp')
New-Item -ItemType Directory -Force $scratch | Out-Null
$settings = @{
    AZURE_CONFIG_DIR = $AzureConfigDirectory
    AZURE_CORE_COLLECT_TELEMETRY = 'false'; AZURE_LOGGING_ENABLE_LOG_FILE = 'false'
    AZURE_EXTENSION_USE_DYNAMIC_INSTALL = 'no'; AZURE_CORE_ENABLE_BROKER_ON_WINDOWS = 'false'
    TEMP = $scratch; TMP = $scratch; DOTNET_CLI_HOME = $scratch
    DOTNET_BUNDLE_EXTRACT_BASE_DIR = $scratch; DOTNET_CLI_TELEMETRY_OPTOUT = '1'
    DOTNET_SKIP_FIRST_TIME_EXPERIENCE = '1'; PYTHONDONTWRITEBYTECODE = '1'
    PATH = (Split-Path $azureCli -Parent) + [IO.Path]::PathSeparator + $env:PATH
}
$previous = @{}
try {
    foreach ($name in $settings.Keys) {
        $previous[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
        [Environment]::SetEnvironmentVariable($name, $settings[$name], 'Process')
    }
    & $tool.FullName sign /fd SHA256 /td SHA256 /tr http://timestamp.acs.microsoft.com /dlib $Dlib /dmdf $metadata $File
    if ($LASTEXITCODE) { throw 'Signeringen misslyckades; stagingfilen får inte publiceras.' }
    & $tool.FullName verify /pa /all /tw $File
    if ($LASTEXITCODE) { throw 'Signaturen kunde inte verifieras.' }
    & "$PSScriptRoot/check-signature.ps1" -File $File
} finally {
    foreach ($name in $previous.Keys) {
        $value = if ($null -eq $previous[$name]) { [NullString]::Value } else { $previous[$name] }
        [Environment]::SetEnvironmentVariable($name, $value, 'Process')
    }
}
