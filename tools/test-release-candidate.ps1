$ErrorActionPreference = 'Stop'
$root = Join-Path (Split-Path $PSScriptRoot -Parent) "target/release-tests/$([guid]::NewGuid())"
$inputDir = New-Item -ItemType Directory -Force -Path (Join-Path $root 'input')
$files = New-Item -ItemType Directory -Path (Join-Path $root 'candidate')
$windows = Join-Path $files.FullName 'DeckStream-Windows-x64.zip'
$source = Join-Path $files.FullName 'DeckStream-Source.zip'
$sums = Join-Path $files.FullName 'SHA256SUMS.txt'
Set-Content -LiteralPath (Join-Path $inputDir.FullName 'deckstream.exe') -Value 'unsigned-test-file'
Compress-Archive -LiteralPath (Join-Path $inputDir.FullName 'deckstream.exe') -DestinationPath $windows
Set-Content -LiteralPath (Join-Path $inputDir.FullName 'Cargo.toml') -Value '[workspace]'
Compress-Archive -LiteralPath (Join-Path $inputDir.FullName 'Cargo.toml') -DestinationPath $source

function Test-Rejection([scriptblock]$Operation, [string]$Expected) {
    try { & $Operation } catch {
        if ($_.Exception.Message.StartsWith($Expected)) { return }
        throw
    }
    throw "Verifieringen accepterade provet som skulle nekas med: $Expected"
}

$verify = { & "$PSScriptRoot/check-release.ps1" -Directory $files.FullName -Version '0.0.0' }
Set-Content -LiteralPath $sums -Value 'fel'
Test-Rejection $verify 'Kontrollsummorna'
@($windows, $source) | ForEach-Object {
    (Get-FileHash -LiteralPath $_).Hash.ToLowerInvariant() + '  ' + [IO.Path]::GetFileName($_)
} | Set-Content -LiteralPath $sums
Test-Rejection $verify 'Ogiltig signatur'
# Den installerade PowerShell-värden kommer från en annan utgivare.
Test-Rejection { & "$PSScriptRoot/check-signature.ps1" -File (Get-Process -Id $PID).Path } 'Ogiltig signatur'
Write-Host 'Fel kontrollsumma, osignerad binär och främmande utgivare avvisades.'

& (Get-Process -Id $PID).Path -NoProfile -File "$PSScriptRoot/test-release-draft.ps1" -Directory $files.FullName
if ($LASTEXITCODE) { throw 'Det isolerade utkastprovet misslyckades.' }
