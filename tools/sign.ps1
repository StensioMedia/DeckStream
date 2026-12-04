param(
    [Parameter(Mandatory)][string]$File,
    [Parameter(Mandatory)][string]$SigningMetadata
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -eq 'true') { throw 'Signering görs lokalt på utgivarens dator.' }
$tool = Get-ChildItem "${env:ProgramFiles(x86)}/Windows Kits/10/bin/10.*/x64/signtool.exe" |
    Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (!$tool) { throw 'Windows SDK med signtool.exe för x64 saknas.' }
$client = Join-Path $env:USERPROFILE 'artifact-signing/client/bin/x64/Azure.CodeSigning.Dlib.dll'
if (!(Test-Path -LiteralPath $client -PathType Leaf)) { throw "Azure Artifact Signing-klienten saknas: $client" }
$metadata = (Resolve-Path -LiteralPath $SigningMetadata).Path
& $tool.FullName sign /fd SHA256 /td SHA256 /tr http://timestamp.acs.microsoft.com /dlib $client /dmdf $metadata $File
if ($LASTEXITCODE) { throw "Signeringen av $File misslyckades." }
& $tool.FullName verify /pa /tw $File
if ($LASTEXITCODE) { throw "Signaturen på $File kunde inte verifieras." }
& "$PSScriptRoot/check-signature.ps1" -File $File
