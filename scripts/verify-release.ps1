[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$ReleaseDirectory,

    [Parameter(Mandatory = $true)]
    [string]$ArchiveName,

    [Parameter(Mandatory = $true)]
    [string]$PublicKey,

    [Parameter(Mandatory = $true)]
    [string]$Verifier,

    [string]$Signature
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Resolve-File {
    param(
        [string]$Path,
        [string]$Label
    )

    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        throw "$Label does not exist or is not a regular file"
    }
    return [System.IO.Path]::GetFullPath($Path)
}

function Get-Sha256 {
    param([string]$Path)

    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Test-IsWithinDirectory {
    param(
        [string]$Path,
        [string]$Directory
    )

    $directoryPath = [System.IO.Path]::GetFullPath($Directory).TrimEnd(
        [System.IO.Path]::DirectorySeparatorChar,
        [System.IO.Path]::AltDirectorySeparatorChar
    )
    $childPath = [System.IO.Path]::GetFullPath($Path)
    $prefix = $directoryPath + [System.IO.Path]::DirectorySeparatorChar
    return $childPath.StartsWith($prefix, [System.StringComparison]::OrdinalIgnoreCase)
}

function Assert-ExactProperties {
    param(
        [object]$Value,
        [string[]]$Expected,
        [string]$Label
    )

    if ($null -eq $Value) {
        throw "$Label is missing"
    }
    $actual = @($Value.PSObject.Properties.Name | Sort-Object)
    $wanted = @($Expected | Sort-Object)
    if (($actual -join "`n") -ne ($wanted -join "`n")) {
        throw "$Label has an unexpected schema"
    }
}

if (-not (Test-Path -LiteralPath $ReleaseDirectory -PathType Container)) {
    throw 'release directory does not exist or is not a directory'
}
$releaseRoot = [System.IO.Path]::GetFullPath($ReleaseDirectory)
if ([string]::IsNullOrWhiteSpace($ArchiveName) -or
    $ArchiveName -ne [System.IO.Path]::GetFileName($ArchiveName) -or
    $ArchiveName -match '[\\/]') {
    throw 'archive name must be a file name without a path'
}

$packageName = $null
if ($ArchiveName -match '^(.+)\.tar\.gz$') {
    $packageName = $Matches[1]
} elseif ($ArchiveName -match '^(.+)\.zip$') {
    $packageName = $Matches[1]
} else {
    throw 'archive name must end in .zip or .tar.gz'
}

$metadataName = "$packageName.release.json"
$archivePath = Resolve-File -Path (Join-Path $releaseRoot $ArchiveName) -Label 'release archive'
$metadataPath = Resolve-File -Path (Join-Path $releaseRoot $metadataName) -Label 'release manifest'
$checksumsPath = Resolve-File -Path (Join-Path $releaseRoot 'SHA256SUMS.txt') -Label 'checksum manifest'
$resolvedPublicKey = Resolve-File -Path $PublicKey -Label 'public key'
if (Test-IsWithinDirectory -Path $resolvedPublicKey -Directory $releaseRoot) {
    throw 'public key must be stored outside the untrusted release directory'
}

$signaturePath = if ([string]::IsNullOrWhiteSpace($Signature)) {
    "$archivePath.sig"
} else {
    $Signature
}
$resolvedSignature = Resolve-File -Path $signaturePath -Label 'detached signature'

$verifierPath = $null
if (Test-Path -LiteralPath $Verifier -PathType Leaf) {
    $verifierPath = [System.IO.Path]::GetFullPath($Verifier)
} else {
    $resolvedVerifier = Get-Command -Name $Verifier -CommandType Application -ErrorAction SilentlyContinue |
        Select-Object -First 1
    if ($null -eq $resolvedVerifier) {
        throw 'verifier executable was not found'
    }
    $verifierPath = $resolvedVerifier.Source
}
if (Test-IsWithinDirectory -Path $verifierPath -Directory $releaseRoot) {
    throw 'verifier executable must be stored outside the untrusted release directory'
}

$metadata = Get-Content -LiteralPath $metadataPath -Raw | ConvertFrom-Json
Assert-ExactProperties -Value $metadata -Expected @(
    'schema', 'name', 'version', 'target', 'commit', 'dirty',
    'source_date_epoch', 'archive', 'archive_sha256', 'binary_sha256', 'signing'
) -Label 'release manifest'
if ($metadata.schema -isnot [long] -and $metadata.schema -isnot [int]) {
    throw 'release manifest schema must be an integer'
}
if ([long]$metadata.schema -ne 1) {
    throw 'release manifest schema must be 1'
}
if ($metadata.name -cne 'ttyd-rs') {
    throw 'release manifest name is invalid'
}
if ($metadata.version -isnot [string] -or
    $metadata.version -notmatch '^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$') {
    throw 'release manifest version is invalid'
}
if ($metadata.target -isnot [string] -or
    $metadata.target -notmatch '^[0-9A-Za-z_.-]+$') {
    throw 'release manifest target is invalid'
}
if ($metadata.commit -isnot [string] -or $metadata.commit -notmatch '^[0-9a-f]{40}$') {
    throw 'release manifest commit is invalid'
}
if ($metadata.dirty -isnot [bool] -or $metadata.dirty) {
    throw 'release manifest reports a dirty working tree'
}
if ($metadata.source_date_epoch -isnot [long] -and $metadata.source_date_epoch -isnot [int]) {
    throw 'release manifest source_date_epoch must be an integer'
}
if ([long]$metadata.source_date_epoch -lt 0) {
    throw 'release manifest source_date_epoch must not be negative'
}
if ($metadata.archive -cne $ArchiveName) {
    throw 'release manifest archive name does not match the supplied archive'
}
if ($metadata.archive_sha256 -isnot [string] -or
    $metadata.archive_sha256 -notmatch '^[0-9a-f]{64}$') {
    throw 'release manifest archive_sha256 is invalid'
}
if ($metadata.binary_sha256 -isnot [string] -or
    $metadata.binary_sha256 -notmatch '^[0-9a-f]{64}$') {
    throw 'release manifest binary_sha256 is invalid'
}
Assert-ExactProperties -Value $metadata.signing -Expected @(
    'signed', 'hook_executed'
) -Label 'release manifest signing metadata'
if ($metadata.signing.signed -isnot [bool] -or -not $metadata.signing.signed) {
    throw 'release manifest does not report an executed signing hook'
}
if ($metadata.signing.hook_executed -isnot [bool] -or -not $metadata.signing.hook_executed) {
    throw 'release manifest does not report an executed signing hook'
}

$checksums = @{}
foreach ($line in Get-Content -LiteralPath $checksumsPath) {
    if ($line -notmatch '^(?<hash>[0-9a-f]{64})  (?<name>[^\\/]+)$') {
        throw 'SHA256SUMS.txt contains a malformed entry'
    }
    $entryHash = $Matches['hash']
    $entryName = $Matches['name']
    if ($entryName -eq '.' -or $entryName -eq '..') {
        throw 'SHA256SUMS.txt contains an invalid file name'
    }
    if ($checksums.ContainsKey($entryName)) {
        throw "SHA256SUMS.txt contains a duplicate entry: $entryName"
    }
    $checksums[$entryName] = $entryHash
}

$expectedEntries = @($ArchiveName, $metadataName) | Sort-Object
$actualEntries = @($checksums.Keys) | Sort-Object
if (($actualEntries -join "`n") -ne ($expectedEntries -join "`n")) {
    throw 'SHA256SUMS.txt must contain exactly the archive and release manifest'
}

$actualArchiveHash = Get-Sha256 -Path $archivePath
$actualMetadataHash = Get-Sha256 -Path $metadataPath
if ($checksums[$ArchiveName] -ne $actualArchiveHash) {
    throw 'archive SHA-256 does not match SHA256SUMS.txt'
}
if ($checksums[$metadataName] -ne $actualMetadataHash) {
    throw 'release manifest SHA-256 does not match SHA256SUMS.txt'
}
if ($metadata.archive_sha256 -ne $actualArchiveHash) {
    throw 'release manifest archive_sha256 does not match the archive'
}

$verifierOutput = & $verifierPath dgst -sha256 -verify $resolvedPublicKey -signature $resolvedSignature $archivePath 2>&1
$verifierExitCode = $LASTEXITCODE
if ($verifierExitCode -ne 0) {
    throw "detached signature verification failed (verifier exit $verifierExitCode)"
}

Write-Output "Verified release manifest and checksums: $ArchiveName"
Write-Output "Verified detached SHA-256 signature with: $verifierPath"
