param(
    [Parameter(Mandatory)][string]$Directory,
    [Parameter(Mandatory)][string]$Version,
    [ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$ExpectedManifestHash
)
$ErrorActionPreference = 'Stop'
$Directory = (Resolve-Path -LiteralPath $Directory).Path
$packages = @('DeckStream-Windows-x64.zip', 'DeckStream-Source.zip')
$expected = @($packages) + 'SHA256SUMS.txt'
$files = @(Get-ChildItem -LiteralPath $Directory -Force)
if ($files.Count -ne 3 -or ($files | Where-Object PSIsContainer) -or
    (Compare-Object $expected $files.Name -CaseSensitive)) { throw 'Oväntade releasefiler.' }
$manifest = Join-Path $Directory 'SHA256SUMS.txt'
if ($PSBoundParameters.ContainsKey('ExpectedManifestHash') -and (Get-FileHash -LiteralPath $manifest).Hash -ine $ExpectedManifestHash) {
    throw 'Det överförda kontrollsummemanifestet skiljer sig från det verifierade utkastet.'
}
$sums = foreach ($name in $packages) {
    (Get-FileHash -LiteralPath (Join-Path $Directory $name) -Algorithm SHA256).Hash.ToLowerInvariant() + '  ' + $name
}
if (Compare-Object $sums (Get-Content -LiteralPath $manifest) -CaseSensitive) {
    throw 'Kontrollsummorna för releasefilerna stämmer inte.'
}

# Kör bara den verifierade exe-filen, i en isolerad mapp utan andra binärer från arkivet.
$root = Join-Path (Split-Path $PSScriptRoot -Parent) 'target/release-verify'
$smoke = New-Item -ItemType Directory -Force -Path (Join-Path $root ([guid]::NewGuid().ToString()))
$exe = Join-Path $smoke.FullName 'deckstream.exe'
$zip = [IO.Compression.ZipFile]::OpenRead((Join-Path $Directory $packages[0]))
try {
    $entries = @($zip.Entries | Where-Object { $_.FullName -ieq 'deckstream.exe' })
    if ($entries.Count -ne 1 -or $entries[0].FullName -cne 'deckstream.exe') { throw 'Ogiltig exe i Windows-arkivet.' }
    [IO.Compression.ZipFileExtensions]::ExtractToFile($entries[0], $exe)
} finally { $zip.Dispose() }
& "$PSScriptRoot/check-signature.ps1" -File $exe

& "$PSScriptRoot/test-packaged-app.ps1" -File $exe -Version $Version
