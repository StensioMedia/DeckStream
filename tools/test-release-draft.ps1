# Körs i en egen PowerShell-process med ofarliga provfiler. Alla gh-anrop besvaras lokalt.
param([Parameter(Mandatory)][string]$Directory)
$ErrorActionPreference = 'Stop'
$fixtureDir = (Resolve-Path -LiteralPath $Directory).Path
$env:GH_TOKEN = 'offline-test'
$env:GITHUB_REF = 'refs/heads/main'
$env:GITHUB_SHA = '0' * 40
$env:GITHUB_REPOSITORY = 'invalid-example/fixture'
$env:RUNNER_TEMP = Split-Path $fixtureDir -Parent
$env:GITHUB_OUTPUT = Join-Path $env:RUNNER_TEMP 'mock-outputs.txt'
$testVersion = python -c "import tomllib; print(tomllib.load(open('Cargo.toml','rb'))['workspace']['package']['version'])"
if ($LASTEXITCODE) { exit $LASTEXITCODE }
$fixtureAssets = @(Get-ChildItem -LiteralPath $fixtureDir -File | ForEach-Object {
    [PSCustomObject]@{ id = "asset-$($_.Name)"; name = $_.Name; state = 'uploaded'
        digest = 'sha256:' + (Get-FileHash -LiteralPath $_.FullName).Hash.ToLowerInvariant() }
})
$fixtureDraft = [PSCustomObject]@{ isDraft = $true; isPrerelease = $true; tagName = "v$testVersion"; databaseId = 12; assets = $fixtureAssets }
$observed = @{ published = 0; extra = $false }
function gh {
    $request = $args -join ' '
    switch -Wildcard ($request) {
        'api repos/invalid-example/fixture/git/ref/tags/*' {
            return (@{object=@{type='commit';sha=$env:GITHUB_SHA}} | ConvertTo-Json)
        }
        'release view *' { return ($fixtureDraft | ConvertTo-Json -Depth 4) }
        'release download *' {
            if ($observed.extra) { Set-Content -LiteralPath (Join-Path $args[-1] unexpected.txt) -Value test }
            foreach ($item in $fixtureAssets) {
                Copy-Item -LiteralPath (Join-Path $fixtureDir $item.name) -Destination $args[-1]
            }
        }
        'api -X PATCH repos/invalid-example/fixture/releases/12 *' {
            if ('prerelease=false' -notin $args -or 'draft=false' -notin $args -or 'make_latest=true' -notin $args) {
                throw 'Publicering måste göra kandidaten till senaste stabila utgåvan.'
            }
            $observed.published++
        }
        default { throw "Oväntat simulerat gh-anrop: $request" }
    }
}

function Assert-Rejection([scriptblock]$Operation, [string]$Message) {
    try { & $Operation } catch {
        if ($_.Exception.Message.StartsWith($Message)) { return }
        throw
    }
    throw "Förväntad avvisning saknades: $Message"
}

& "$PSScriptRoot/release-draft.ps1" -Mode Fetch
$sent = @{}
foreach ($line in Get-Content -LiteralPath $env:GITHUB_OUTPUT) {
    $key, $value = $line.Split('=', 2)
    $sent[$key] = $value
}
if ($sent.version -cne $testVersion -or $sent.id -cne '12' -or !$sent.assets) { throw 'Fel utkastmetadata.' }
$verify = { & "$PSScriptRoot/check-release.ps1" -Directory $sent.directory -Version $sent.version -ExpectedManifestHash $sent.sums }
Assert-Rejection $verify 'Ogiltig signatur'
Add-Content -LiteralPath (Join-Path $sent.directory 'SHA256SUMS.txt') -Value 'ändrad under överföringen'
Assert-Rejection $verify 'Det överförda kontrollsummemanifestet'

$observed.extra = $true
Assert-Rejection { & "$PSScriptRoot/release-draft.ps1" -Mode Fetch } 'Oväntade filer hämtades'
$observed.extra = $false

$publish = { & "$PSScriptRoot/release-draft.ps1" -Mode Publish -VerifiedId $sent.id -VerifiedAssets $sent.assets }
$fixtureDraft.databaseId = 13
Assert-Rejection $publish 'Utkastet eller dess filer'
$fixtureDraft.databaseId = 12
$original = $fixtureAssets[0].id
$fixtureAssets[0].id = 'ersatt-fil'
Assert-Rejection $publish 'Utkastet eller dess filer'
$fixtureAssets[0].id = $original
$digest = $fixtureAssets[0].digest
$fixtureAssets[0].digest = 'sha256:' + ('f' * 64)
Assert-Rejection $publish 'Utkastet eller dess filer'
$fixtureAssets[0].digest = $digest
& $publish
if ($observed.published -ne 1) { throw 'Fel antal simulerade publiceringsanrop.' }
Write-Host 'Verifierade manifestöverlämning, utkast-id, fil-id och SHA-256 med lokala provdata.'
