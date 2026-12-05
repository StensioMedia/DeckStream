# Kör från PowerShell med: pwsh -File tools/check.ps1
param([switch]$RustOnly, [string]$Python = 'python')
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Push-Location $root
try {
    $env:CARGO_TARGET_DIR = Join-Path $root 'target'
    $env:CARGO_HOME = Join-Path $root 'target/cargo-home'
    $env:TEMP = Join-Path $root 'target/tmp'
    $env:TMP = $env:TEMP
    New-Item -ItemType Directory -Force -Path $env:TEMP,$env:CARGO_HOME | Out-Null
    & $Python -B "$PSScriptRoot/test-architecture.py"
    if ($LASTEXITCODE) { throw 'Arkitekturproven misslyckades.' }
    & "$PSScriptRoot/check-size.ps1"
    & "$PSScriptRoot/test-ssh-settings.ps1"
    & "$PSScriptRoot/test-codex-review.ps1"
    & "$PSScriptRoot/test-launcher.ps1"
    & "$PSScriptRoot/test-signing.ps1"
    & $Python -B "$PSScriptRoot/test-package-signing.py"
    if ($LASTEXITCODE) { throw 'Signeringspaketproven misslyckades.' }
    & $Python -B "$PSScriptRoot/test-verify-release.py"
    if ($LASTEXITCODE) { throw 'Publiceringsverifieringsproven misslyckades.' }
    & "$PSScriptRoot/test-release-candidate.ps1"

    $failures = @()
    foreach ($manifest in @('Cargo.toml', 'tools/usb-probe/Cargo.toml')) {
        $checks = @(
            @('fmt', '--manifest-path', $manifest, '--all', '--check'),
            @('clippy', '--locked', '--manifest-path', $manifest, '--all-targets', '--', '-D', 'warnings'),
            @('test', '--locked', '--manifest-path', $manifest, '--', '--test-threads=2'),
            @('deny', '--manifest-path', $manifest, 'check')
        )
        foreach ($check in $checks) {
            Write-Host "cargo $check"
            & cargo @check
            if ($LASTEXITCODE -ne 0) { $failures += "cargo $check" }
        }
    }
    if (-not $RustOnly) {
        $bash = Get-Command bash -ErrorAction SilentlyContinue
        if ($env:ProgramFiles) {
            $gitBash = Join-Path $env:ProgramFiles 'Git/bin/bash.exe'
            if (Test-Path -LiteralPath $gitBash) { $bash = Get-Command $gitBash }
        }
        $shellcheck = Get-Command shellcheck -ErrorAction SilentlyContinue
        if ($shellcheck) {
            $scripts = @('server-scripts/deck-run', 'server-scripts/test-deck-run.sh')
            foreach ($optional in @('server-scripts/install-brain-metrics.sh', 'server-scripts/enable-deck-controls.sh')) {
                if (Test-Path -LiteralPath $optional) { $scripts += $optional }
            }
            & $shellcheck.Source @scripts
            if ($LASTEXITCODE) { $failures += 'ShellCheck' }
        } else {
            $failures += 'ShellCheck saknas'
        }
        if ($bash) {
            $env:TMPDIR = $env:TEMP.Replace('\','/')
            & $bash.Source server-scripts/test-deck-run.sh
            if ($LASTEXITCODE) { $failures += 'deck-run-provet' }
        } else {
            $failures += 'Bash saknas'
        }
    }
    if ($failures.Count) { throw ("Underkända kontroller: " + ($failures -join ', ')) }
} finally {
    Pop-Location
}
