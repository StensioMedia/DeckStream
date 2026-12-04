param(
    [Parameter(Mandatory)][string]$File,
    [ValidatePattern('^[0-9a-fA-F]{64}$')][string]$ExpectedSHA256
)
$ErrorActionPreference = 'Stop'
$publisher = 'Stensiö Media Enterprise AB'
$File = (Resolve-Path -LiteralPath $File).ProviderPath
$stream = [IO.File]::Open($File, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read)
try {
    $digest = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($stream))
    if ($ExpectedSHA256 -and $digest -ine $ExpectedSHA256) {
        throw "SHA-256 motsvarar inte de verifierade paketbyten: $File."
    }
    $signature = Get-AuthenticodeSignature -LiteralPath $File
    if ($signature.SignatureType -ne 'Authenticode' -or $signature.Status -ne 'Valid' -or
        -not $signature.TimeStamperCertificate -or -not $signature.SignerCertificate -or
        $signature.SignerCertificate.GetNameInfo('SimpleName', $false) -cne $publisher) {
        throw "Ogiltig signatur, utgivare eller tidsstämpel på $File."
    }
} finally {
    $stream.Dispose()
}
