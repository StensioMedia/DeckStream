param([Parameter(Mandatory)][string]$File)
$ErrorActionPreference = 'Stop'
$publisher = 'Stensiö Media Enterprise AB'
$signature = Get-AuthenticodeSignature -LiteralPath $File
if ($signature.SignatureType -ne 'Authenticode' -or $signature.Status -ne 'Valid' -or
    -not $signature.TimeStamperCertificate -or -not $signature.SignerCertificate -or
    $signature.SignerCertificate.GetNameInfo('SimpleName', $false) -cne $publisher) {
    throw "Ogiltig signatur, utgivare eller tidsstämpel på $File."
}
