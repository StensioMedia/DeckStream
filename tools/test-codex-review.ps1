# Provar den inbäddade granskningsfunktionen utan mappdialog eller riktig Codex.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$script = Join-Path $root 'crates/adapters/src/windows/desktop/codex_review.ps1'
$tokens = $null
$errors = $null
$ast = [Management.Automation.Language.Parser]::ParseFile($script, [ref]$tokens, [ref]$errors)
if ($errors.Count) { throw $errors[0] }
$function = $ast.Find({
    param($node)
    $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq 'Invoke-CodexReview'
}, $true)
if (!$function) { throw 'Den inbäddade granskningsfunktionen saknas.' }
. ([scriptblock]::Create($function.Extent.Text))
$data = Join-Path $root ('target/test-runs/codex-review-' + [guid]::NewGuid().ToString('N'))
$project = Join-Path $data 'project & spaces'
$outside = Join-Path $data 'outside'
$toolDir = Join-Path $data 'fake tools'
New-Item -ItemType Directory -Force $project,$outside,$toolDir | Out-Null
$git = (Get-Command git.exe -CommandType Application | Select-Object -First 1).Source
& $git -c init.templateDir= init --quiet $project
if ($LASTEXITCODE) { throw 'Testets Git-arbetskopia kunde inte skapas.' }
$env:DECKSTREAM_REVIEW_TEST_RECORD = Join-Path $data 'arguments.txt'
@'
@echo off
cd > "%DECKSTREAM_REVIEW_TEST_RECORD%"
echo %* >> "%DECKSTREAM_REVIEW_TEST_RECORD%"
exit /b 7
'@ | Set-Content -LiteralPath (Join-Path $toolDir 'codex.cmd') -Encoding ascii
$priorPath = $env:PATH
$priorCeiling = $env:GIT_CEILING_DIRECTORIES
$priorLocation = (Get-Location).Path
try {
    $env:PATH = $toolDir + ';' + (Split-Path -Parent $git) + ';' + [Environment]::SystemDirectory
    $env:GIT_CEILING_DIRECTORIES = $data
    Invoke-CodexReview $project
    $record = @(Get-Content -LiteralPath $env:DECKSTREAM_REVIEW_TEST_RECORD)
    if ($record[0] -ne $project -or $record[1].Trim() -ne 'review') {
        throw 'Fel projektmapp eller argument skickades till Codex.'
    }
    if ((Get-Location).Path -ne $priorLocation) { throw 'Granskningsfunktionen återställde inte arbetsmappen.' }
    foreach ($directory in @($outside, (Join-Path $data 'missing'))) {
        $rejected = $false
        try { Invoke-CodexReview $directory 2>$null } catch { $rejected = $true }
        if (!$rejected) { throw 'En mapp utan Git-arbetskopia accepterades.' }
    }
    Remove-Item -LiteralPath (Join-Path $toolDir 'codex.cmd')
    $rejected = $false
    try { Invoke-CodexReview $project } catch { $rejected = $true }
    if (!$rejected) { throw 'Saknad Codex accepterades.' }
} finally {
    $env:PATH = $priorPath
    $env:GIT_CEILING_DIRECTORIES = $priorCeiling
    Remove-Item Env:DECKSTREAM_REVIEW_TEST_RECORD -ErrorAction SilentlyContinue
}
Write-Host 'Codex review-proven godkända. Ingen dialog eller riktig granskning startades.'
