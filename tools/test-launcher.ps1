# Kör startfilens katalogval med start-kommandot ersatt av utskrift.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$data = Join-Path $root ('target/test-runs/launcher-' + [guid]::NewGuid().ToString('N'))
$programDir = Join-Path $data 'DeckStream'
$existing = Join-Path $data 'DeckStream-data'
New-Item -ItemType Directory -Force $programDir | Out-Null
$launcher = Get-Content -LiteralPath (Join-Path $root 'Starta DeckStream.cmd') -Raw
$mock = $launcher.Replace('start "" "%program%"', 'echo LAUNCH "%program%"')
if ($mock -match '(?im)^\s*start ') { throw 'Startkommandot kunde inte isoleras.' }
$script = Join-Path $programDir 'Starta DeckStream.cmd'
Set-Content -LiteralPath $script -Value $mock -Encoding ascii
Set-Content -LiteralPath (Join-Path $programDir 'deckstream.exe') -Value '' -Encoding ascii
$default = (& cmd.exe /d /c "`"$script`"") -join "`n"
if ($LASTEXITCODE -ne 0 -or $default -notmatch 'LAUNCH.* --open' -or $default -match '--data-dir') {
    throw 'En ny installation valde inte standardkatalogen.'
}
New-Item -ItemType Directory -Force $existing | Out-Null
Set-Content -LiteralPath (Join-Path $existing 'config.json') -Value '{}' -Encoding ascii
$legacy = (& cmd.exe /d /c "`"$script`"") -join "`n"
if ($LASTEXITCODE -ne 0 -or !$legacy.Contains('--data-dir "' + $existing + '"')) {
    throw 'En befintlig syskonkatalog valdes inte.'
}
Write-Host 'Startfilsproven godkända. Inget program eller användardialog startades.'
