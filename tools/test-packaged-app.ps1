param([Parameter(Mandatory)][string]$File, [Parameter(Mandatory)][string]$Version)
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $File).Path
$base = Join-Path (Split-Path $PSScriptRoot -Parent) 'target/smoke'
$smoke = New-Item -ItemType Directory -Force -Path (Join-Path $base ([guid]::NewGuid().ToString()))

function Test-PackagedApp([string[]]$Arguments, [string]$Stdout) {
    $process = Start-Process -FilePath $exe -ArgumentList $Arguments -WorkingDirectory $smoke.FullName `
        -WindowStyle Hidden -RedirectStandardOutput $Stdout -PassThru
    try {
        if (!$process.WaitForExit(30000)) {
            $process.Kill($true)
            throw 'Det signerade programmet avslutade inte startprovet inom 30 sekunder.'
        }
        if ($process.ExitCode -ne 0) { throw "Startprovet gav exitkod $($process.ExitCode)." }
    } finally { $process.Dispose() }
}

$reported = Join-Path $smoke.FullName 'version.txt'
Test-PackagedApp -Arguments @('--version') -Stdout $reported
if ((Get-Content -LiteralPath $reported -Raw).Trim() -cne "DeckStream $Version") {
    throw 'Fel programversion i Windows-arkivet.'
}
Test-PackagedApp -Arguments @('--virtual', '--headless', '--data-dir', 'data', '--run-ms', '750') `
    -Stdout (Join-Path $smoke.FullName 'smoke.txt')
if (!(Test-Path -LiteralPath (Join-Path $smoke.FullName 'data/layout.json') -PathType Leaf)) {
    throw 'Startprovet skapade ingen isolerad layout.'
}
