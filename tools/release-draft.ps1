param(
    [Parameter(Mandatory)][ValidateSet('Fetch', 'Publish')][string]$Mode,
    [string]$VerifiedId,
    [string]$VerifiedAssets
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_REF -ne 'refs/heads/main') { throw 'Kör releaseflödet från main.' }
$repo = $env:GITHUB_REPOSITORY
$version = python -c "import tomllib; print(tomllib.load(open('Cargo.toml','rb'))['workspace']['package']['version'])"
if ($LASTEXITCODE -or $version -notmatch '^\d+\.\d+\.\d+$') { throw 'Ogiltig paketversion.' }
$tag = "v$version"
$packageNames = @('DeckStream-Windows-x64.zip', 'DeckStream-Source.zip', 'SHA256SUMS.txt')

function Get-RepoJson([string]$Route) {
    $data = gh api "repos/$repo/$Route"
    if ($LASTEXITCODE) { throw "GitHub-anropet misslyckades: $Route" }
    ($data -join [Environment]::NewLine) | ConvertFrom-Json
}

function Get-Candidate {
    $ref = (Get-RepoJson "git/ref/tags/$tag").object
    while ($ref.type -eq 'tag') { $ref = (Get-RepoJson "git/tags/$($ref.sha)").object }
    if ($ref.type -ne 'commit' -or $ref.sha -cne $env:GITHUB_SHA) { throw 'Taggen avser en annan commit.' }
    $json = gh release view $tag --repo $repo --json databaseId,isDraft,tagName,assets
    if ($LASTEXITCODE) { throw 'Releaseutkast saknas.' }
    $candidate = ($json -join [Environment]::NewLine) | ConvertFrom-Json
    if (!$candidate.isDraft -or $candidate.tagName -cne $tag -or $candidate.assets.Count -ne 3 -or
        (Compare-Object $packageNames $candidate.assets.name -CaseSensitive)) { throw 'Fel utkast eller releaseinnehåll.' }
    foreach ($asset in $candidate.assets) {
        if ($asset.digest -cnotmatch '^sha256:[0-9a-f]{64}$' -or $asset.state -ine 'uploaded') {
            throw "Tillgången $($asset.name) saknar verifierbar SHA-256."
        }
    }
    $candidate
}

$candidate = Get-Candidate
$id = [string]$candidate.databaseId
$assets = ($candidate.assets | Sort-Object name | ForEach-Object { "$($_.id):$($_.digest)" }) -join ','
if ($Mode -eq 'Publish') {
    if (!$VerifiedId -or $id -cne $VerifiedId -or $assets -cne $VerifiedAssets) {
        throw 'Utkastet eller dess filer har ändrats efter verifieringen.'
    }
    gh api -X PATCH "repos/$repo/releases/$id" -F draft=false -F prerelease=false -f make_latest=true --silent
    if ($LASTEXITCODE) { throw 'Publiceringen misslyckades.' }
    return
}
$directory = New-Item -ItemType Directory -Path (Join-Path $env:RUNNER_TEMP "deckstream-$([guid]::NewGuid())")
$filters = foreach ($name in $packageNames) { '--pattern'; $name }
gh release download $tag --repo $repo @filters --dir $directory.FullName
if ($LASTEXITCODE) { throw 'Kunde inte hämta releasefilerna.' }
$downloaded = @(Get-ChildItem -LiteralPath $directory.FullName -Force)
if ($downloaded.Count -ne $packageNames.Count -or ($downloaded | Where-Object PSIsContainer) -or
    (Compare-Object $packageNames $downloaded.Name -CaseSensitive)) { throw 'Oväntade filer hämtades från utkastet.' }
foreach ($asset in $candidate.assets) {
    $actual = (Get-FileHash -LiteralPath (Join-Path $directory.FullName $asset.name)).Hash.ToLowerInvariant()
    if ("sha256:$actual" -cne $asset.digest) { throw "Filen $($asset.name) ändrades under hämtningen." }
}
"directory=$($directory.FullName)" >> $env:GITHUB_OUTPUT
"version=$version" >> $env:GITHUB_OUTPUT
"sums=$((Get-FileHash -LiteralPath (Join-Path $directory.FullName 'SHA256SUMS.txt')).Hash)" >> $env:GITHUB_OUTPUT
"id=$id" >> $env:GITHUB_OUTPUT
"assets=$assets" >> $env:GITHUB_OUTPUT
