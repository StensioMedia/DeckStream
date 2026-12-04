param([string]$ProjectDir)
$ErrorActionPreference = 'Stop'

function Select-ReviewProject {
    Add-Type -AssemblyName System.Windows.Forms
    [Windows.Forms.Application]::EnableVisualStyles()
    $dialog = [Windows.Forms.FolderBrowserDialog]::new()
    $dialog.Description = 'Välj projektmapp för Codex review'
    $dialog.ShowNewFolderButton = $false
    $dialog.SelectedPath = [Environment]::GetFolderPath('MyDocuments')
    try {
        if ($dialog.ShowDialog() -ne [Windows.Forms.DialogResult]::OK) { return $null }
        return $dialog.SelectedPath
    } finally { $dialog.Dispose() }
}

function Invoke-CodexReview([string]$directory) {
    if (!(Test-Path -LiteralPath $directory -PathType Container)) { throw 'Projektmappen finns inte.' }
    $directory = (Resolve-Path -LiteralPath $directory).Path
    $inside = & git.exe --no-optional-locks -C $directory rev-parse --is-inside-work-tree
    if ($LASTEXITCODE -ne 0 -or $inside -ne 'true') { throw 'Välj en mapp i ett Git-projekt.' }
    $codex = Get-Command codex.exe,codex.cmd -CommandType Application -ErrorAction SilentlyContinue |
        Select-Object -First 1
    if (!$codex) { throw 'Codex kunde inte hittas på datorn.' }
    Push-Location -LiteralPath $directory
    try {
        Write-Host "Granskar $directory`n"
        & $codex.Source review
        Write-Host "`nCodex review avslutades med exitkod $LASTEXITCODE."
    } finally { Pop-Location }
}

try {
    $Host.UI.RawUI.WindowTitle = 'DeckStream – Codex review'
    if (!$ProjectDir) { $ProjectDir = Select-ReviewProject }
    if (!$ProjectDir) {
        Write-Host 'Granskningen avbröts.'
        exit 0
    }
    Invoke-CodexReview $ProjectDir
} catch {
    Write-Host $_.Exception.Message -ForegroundColor Red
}
$null = Read-Host 'Tryck Enter för att stänga'
