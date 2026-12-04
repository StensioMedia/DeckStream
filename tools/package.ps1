# Skapar det fristående Windows-paketet från det låsta Rust-bygget.
param([string]$Python = 'python', [string]$SignedBinary)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$previousFlags = $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS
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
    if ($SignedBinary) {
        $SignedBinary = (Resolve-Path -LiteralPath $SignedBinary).Path
        & "$PSScriptRoot/check-signature.ps1" -File $SignedBinary
        if (!(Test-Path -LiteralPath 'dist/DeckStream-Source.zip' -PathType Leaf)) {
            throw 'Förbered det granskade källarkivet innan det signerade paketet skapas.'
        }
    } else {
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
    }
    $packageArguments = @('-B', 'tools/package-zip.py', '--binary')
    if ($SignedBinary) {
        $packageArguments += @($SignedBinary, '--require-signature')
    } else {
        $packageArguments += Join-Path $env:CARGO_TARGET_DIR 'x86_64-pc-windows-msvc/release/deckstream.exe'
    }
    & $Python @packageArguments
    if ($LASTEXITCODE) { throw 'Paketeringen misslyckades.' }
    & $Python -B -c 'import sys; sys.path.insert(0, "tools"); from public_release import write_checksums; write_checksums()'
    if ($LASTEXITCODE) { throw 'Kontrollsummorna kunde inte skapas.' }
} finally {
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = $previousFlags
    Pop-Location
}
