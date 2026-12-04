# Testar endast tolkningen av sparade inställningar, utan SSH eller systemändringar.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$script = Join-Path $root 'crates/adapters/src/windows/desktop/brain_ssh.ps1'
$tokens = $null
$errors = $null
$ast = [Management.Automation.Language.Parser]::ParseFile($script, [ref]$tokens, [ref]$errors)
if ($errors.Count) { throw $errors[0] }
$function = $ast.Find({
    param($node)
    $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq 'Get-BrainSettings'
}, $true)
if (!$function) { throw 'Inställningsläsaren saknas.' }
. ([scriptblock]::Create($function.Extent.Text))
$data = Join-Path $root ('target/test-runs/ssh-settings-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $data -Force | Out-Null

function Set-Fixture([string]$alias, [string[]]$units) {
    @{ servers = @{ brain = @{ ssh_alias = $alias } } } | ConvertTo-Json -Depth 8 |
        Set-Content -LiteralPath (Join-Path $data 'config.json') -Encoding utf8
    $keys = @{}
    for ($i = 0; $i -lt $units.Count; $i++) {
        $keys["$i"] = @{ tile = @{ type = 'ssh_metrics'; server = 'brain'; show = 'service'; name = $units[$i] } }
    }
    @{ pages = @(@{ keys = $keys }) } | ConvertTo-Json -Depth 8 |
        Set-Content -LiteralPath (Join-Path $data 'layout.json') -Encoding utf8
}

function Assert-Rejected([string]$alias, [string[]]$units) {
    Set-Fixture $alias $units
    $rejected = $false
    try { $null = Get-BrainSettings $data } catch { $rejected = $true }
    if (!$rejected) { throw 'Osäkra eller tvetydiga inställningar accepterades.' }
}

Set-Fixture 'deck@old.example.invalid' @('brain.service', 'brain.service')
$legacy = Get-BrainSettings $data
if ($legacy.Target -ne 'deck@old.example.invalid' -or $legacy.Unit -ne 'brain.service') {
    throw 'En befintlig installations SSH-mål eller tjänst ändrades.'
}
Set-Fixture 'my-server-alias' @('custom@night.service')
$custom = Get-BrainSettings $data
if ($custom.Target -ne 'my-server-alias' -or $custom.Unit -ne 'custom@night.service') {
    throw 'Egna sparade inställningar lästes inte.'
}
Assert-Rejected 'host -o ProxyCommand=unexpected' @('safe.service')
Assert-Rejected '-bad-option' @('safe.service')
Assert-Rejected 'my-server' @('bad;command')
Assert-Rejected 'my-server' @('one.service', 'two.service')
Assert-Rejected 'my-server' @()
Assert-Rejected '' @('safe.service')
Write-Host 'SSH-inställningsprov godkända. Inga anslutningar eller systemändringar utfördes.'
