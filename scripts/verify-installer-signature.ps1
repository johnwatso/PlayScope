param([Parameter(Mandatory)][string]$Path)

$ErrorActionPreference = 'Stop'
$expectedPublisher = 'PlayScope'
$signature = Get-AuthenticodeSignature -LiteralPath $Path

if ($signature.Status -ne [System.Management.Automation.SignatureStatus]::Valid) {
  throw "The installer does not have a valid Authenticode signature: $($signature.StatusMessage)"
}
if (-not $signature.TimeStamperCertificate) {
  throw 'The installer signature does not have a trusted timestamp.'
}
$publisher = $signature.SignerCertificate.GetNameInfo([Security.Cryptography.X509Certificates.X509NameType]::SimpleName, $false)
if ($publisher -cne $expectedPublisher) {
  throw "The installer publisher is '$publisher', not '$expectedPublisher'."
}

Write-Output "Verified Authenticode publisher: $publisher"
