# Skapar det fristående Windows-paketet från det låsta Rust-bygget.
param([string]$Python = 'python', [string]$SigningMetadata)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$previousFlags = $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS
if ($SigningMetadata) { $SigningMetadata = (Resolve-Path -LiteralPath $SigningMetadata).Path }
Push-Location $root
try {
    $env:CARGO_HOME = Join-Path $root 'target/cargo-home'
    $env:CARGO_TARGET_DIR = Join-Path $root 'target'
    $env:TEMP = Join-Path $root 'target/tmp'
    $env:TMP = $env:TEMP
    New-Item -ItemType Directory -Force $env:TEMP,$env:CARGO_HOME | Out-Null
    & $Python -B tools/package-source.py --check
    if ($LASTEXITCODE) { throw 'Den publika filkontrollen misslyckades.' }
    & $Python -B tools/test-public-release.py
    if ($LASTEXITCODE) { throw 'Publiceringsproven misslyckades.' }
    if (!(rustc -vV | Select-String '^host: x86_64-pc-windows-msvc$')) {
        throw 'Paketeringen kräver Rust för Windows x64 MSVC.'
    }
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = '-C target-feature=+crt-static'
    cargo build --release --locked --target x86_64-pc-windows-msvc -p deckstream
    if ($LASTEXITCODE) { throw 'Releasebygget misslyckades.' }
    $metadata = cargo metadata --locked --format-version 1 --filter-platform x86_64-pc-windows-msvc
    if ($LASTEXITCODE) { throw 'Beroendelistan kunde inte läsas.' }
    $file = Join-Path $root 'target/metadata-windows.json'
    [IO.File]::WriteAllText($file, ($metadata -join [Environment]::NewLine), [Text.UTF8Encoding]::new($false))
    & $Python -B tools/package-source.py
    if ($LASTEXITCODE) { throw 'Källexporten eller PDF-bygget misslyckades.' }
    $binary = Join-Path $env:CARGO_TARGET_DIR 'x86_64-pc-windows-msvc/release/deckstream.exe'
    if ($SigningMetadata) {
        $staging = New-Item -ItemType Directory -Force -Path (Join-Path $root 'target/signing')
        $signed = Join-Path $staging.FullName 'deckstream.exe'
        Copy-Item -LiteralPath $binary -Destination $signed -Force
        & "$PSScriptRoot/sign.ps1" -File $signed -SigningMetadata $SigningMetadata
        $binary = $signed
    }
    & $Python -B tools/package-zip.py --binary $binary
    if ($LASTEXITCODE) { throw 'Paketeringen misslyckades.' }
    & $Python -B -c 'import sys; sys.path.insert(0, "tools"); from public_release import write_checksums; write_checksums()'
    if ($LASTEXITCODE) { throw 'Kontrollsummorna kunde inte skapas.' }
} finally {
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = $previousFlags
    Pop-Location
}
