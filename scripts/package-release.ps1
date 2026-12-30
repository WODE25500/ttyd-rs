[CmdletBinding()]
param(
    [string]$Target,
    [string]$OutputDirectory,
    [string]$SignCommand,
    [string[]]$SignArgument = @(),
    [switch]$AllowDirty
)

$ErrorActionPreference = 'Stop'
$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$cargoCommand = Get-Command cargo -CommandType Application -ErrorAction SilentlyContinue
$cargo = if ($cargoCommand) {
    $cargoCommand.Source
} else {
    Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
}
$rustcCommand = Get-Command rustc -CommandType Application -ErrorAction SilentlyContinue
$rustc = if ($rustcCommand) {
    $rustcCommand.Source
} else {
    Join-Path $env:USERPROFILE '.cargo\bin\rustc.exe'
}
if (-not (Test-Path -LiteralPath $cargo -PathType Leaf)) { throw "cargo not found: $cargo" }
if (-not (Test-Path -LiteralPath $rustc -PathType Leaf)) { throw "rustc not found: $rustc" }

Push-Location $repoRoot
try {
    $dirty = & git status --porcelain
    if ($LASTEXITCODE -ne 0) { throw 'git status failed' }
    if ($dirty -and -not $AllowDirty) {
        throw 'working tree is dirty; commit changes or pass -AllowDirty'
    }

    $metadataJson = & $cargo metadata --no-deps --format-version 1
    if ($LASTEXITCODE -ne 0) { throw 'cargo metadata failed' }
    $metadata = $metadataJson | ConvertFrom-Json
    $version = [string]$metadata.packages[0].version

    $hostLine = & $rustc -vV | Where-Object { $_ -like 'host:*' }
    if ($LASTEXITCODE -ne 0 -or -not $hostLine) { throw 'rustc host detection failed' }
    $targetTriple = if ($Target) { $Target } else { ($hostLine -split ' ', 2)[1].Trim() }

    $buildArgs = @('build', '--release', '--locked')
    if ($Target) { $buildArgs += @('--target', $Target) }
    & $cargo @buildArgs
    if ($LASTEXITCODE -ne 0) { throw 'release build failed' }

    $binaryName = if ($targetTriple -match 'windows') { 'ttyd-rs.exe' } else { 'ttyd-rs' }
    $binaryDirectory = if ($Target) {
        Join-Path $repoRoot (Join-Path 'target' (Join-Path $Target 'release'))
    } else {
        Join-Path $repoRoot 'target\release'
    }
    $binaryPath = Join-Path $binaryDirectory $binaryName
    if (-not (Test-Path -LiteralPath $binaryPath -PathType Leaf)) {
        throw "release binary is missing: $binaryPath"
    }

    $commit = (& git rev-parse HEAD).Trim()
    if ($LASTEXITCODE -ne 0 -or $commit -notmatch '^[0-9a-f]{40}$') {
        throw 'git commit detection failed'
    }
    $epochText = (& git show -s --format=%ct HEAD).Trim()
    if ($LASTEXITCODE -ne 0 -or $epochText -notmatch '^\d+$') {
        throw 'source date detection failed'
    }
    $sourceDateEpoch = [int64]$epochText

    $distRoot = if ($OutputDirectory) {
        [System.IO.Path]::GetFullPath($OutputDirectory)
    } else {
        Join-Path $repoRoot 'dist'
    }
    New-Item -ItemType Directory -Path $distRoot -Force | Out-Null

    $packageName = "ttyd-rs-$version-$targetTriple"
    $archiveName = "$packageName.zip"
    $releaseMetadataName = "$packageName.release.json"
    $checksumsName = 'SHA256SUMS.txt'
    $archivePath = Join-Path $distRoot $archiveName
    $releaseMetadataPath = Join-Path $distRoot $releaseMetadataName
    $checksumsPath = Join-Path $distRoot $checksumsName
    foreach ($path in @($archivePath, $releaseMetadataPath, $checksumsPath)) {
        if (Test-Path -LiteralPath $path) {
            throw "output already exists; use a fresh -OutputDirectory: $path"
        }
    }

    $stageParent = Join-Path $distRoot ('.package-stage-' + [guid]::NewGuid().ToString('N'))
    $packageRoot = Join-Path $stageParent $packageName
    New-Item -ItemType Directory -Path (Join-Path $packageRoot 'bin') -Force | Out-Null
    New-Item -ItemType Directory -Path (Join-Path $packageRoot 'docs') -Force | Out-Null
    New-Item -ItemType Directory -Path (Join-Path $packageRoot 'docs\governance') -Force | Out-Null
    New-Item -ItemType Directory -Path (Join-Path $packageRoot 'licenses') -Force | Out-Null

    try {
        Copy-Item -LiteralPath $binaryPath -Destination (Join-Path $packageRoot (Join-Path 'bin' $binaryName))
        Copy-Item -LiteralPath (Join-Path $repoRoot 'README.md') -Destination $packageRoot
        Copy-Item -LiteralPath (Join-Path $repoRoot 'LICENSE') -Destination $packageRoot
        Copy-Item -LiteralPath (Join-Path $repoRoot 'THIRD_PARTY_NOTICES.md') -Destination $packageRoot
        Copy-Item -LiteralPath (Join-Path $repoRoot 'docs\compatibility.md') -Destination (Join-Path $packageRoot 'docs')
        Copy-Item -LiteralPath (Join-Path $repoRoot 'docs\release.md') -Destination (Join-Path $packageRoot 'docs')
        Copy-Item -LiteralPath (Join-Path $repoRoot 'docs\governance.md') -Destination (Join-Path $packageRoot 'docs')
        Copy-Item -LiteralPath (Join-Path $repoRoot 'docs\signing.md') -Destination (Join-Path $packageRoot 'docs')
        Copy-Item -LiteralPath (Join-Path $repoRoot 'docs\governance\branch-protection-main.json') -Destination (Join-Path $packageRoot 'docs\governance')
        Copy-Item -LiteralPath (Join-Path $repoRoot 'frontend\LICENSE.ttyd.txt') -Destination (Join-Path $packageRoot 'licenses')
        Copy-Item -LiteralPath (Join-Path $repoRoot 'frontend\LICENSE.xterm.txt') -Destination (Join-Path $packageRoot 'licenses')

        $binaryHash = (Get-FileHash -LiteralPath (Join-Path $packageRoot (Join-Path 'bin' $binaryName)) -Algorithm SHA256).Hash.ToLowerInvariant()
        $buildInfo = [ordered]@{
            name = 'ttyd-rs'
            version = $version
            target = $targetTriple
            commit = $commit
            source_date_epoch = $sourceDateEpoch
            binary = "bin/$binaryName"
            binary_sha256 = $binaryHash
        }
        $buildInfo | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $packageRoot 'BUILD-INFO.json') -Encoding utf8NoBOM

        $fixedZipTime = [DateTimeOffset]::FromUnixTimeSeconds([Math]::Max($sourceDateEpoch, 315532800)).UtcDateTime
        Add-Type -AssemblyName System.IO.Compression
        $archiveStream = [System.IO.File]::Open($archivePath, [System.IO.FileMode]::CreateNew)
        try {
            $zip = [System.IO.Compression.ZipArchive]::new($archiveStream, [System.IO.Compression.ZipArchiveMode]::Create, $false)
            try {
                $files = Get-ChildItem -LiteralPath $packageRoot -Recurse -File | Sort-Object FullName
                foreach ($file in $files) {
                    $relative = $file.FullName.Substring($packageRoot.Length + 1).Replace('\', '/')
                    $entryName = "$packageName/$relative"
                    $entry = $zip.CreateEntry($entryName, [System.IO.Compression.CompressionLevel]::Optimal)
                    $entry.LastWriteTime = $fixedZipTime
                    $input = [System.IO.File]::OpenRead($file.FullName)
                    $output = $entry.Open()
                    try {
                        $input.CopyTo($output)
                    } finally {
                        $output.Dispose()
                        $input.Dispose()
                    }
                }
            } finally {
                $zip.Dispose()
            }
        } finally {
            $archiveStream.Dispose()
        }
    } finally {
        $resolvedDist = [System.IO.Path]::GetFullPath($distRoot)
        $resolvedStage = [System.IO.Path]::GetFullPath($stageParent)
        $expectedPrefix = $resolvedDist.TrimEnd('\', '/') + [System.IO.Path]::DirectorySeparatorChar
        if ($resolvedStage.StartsWith($expectedPrefix, [System.StringComparison]::OrdinalIgnoreCase) -and
            ([System.IO.Path]::GetFileName($resolvedStage)).StartsWith('.package-stage-')) {
            if (Test-Path -LiteralPath $resolvedStage) {
                Remove-Item -LiteralPath $resolvedStage -Recurse -Force
            }
        }
    }

    $signed = $false
    if ($SignCommand) {
        & $SignCommand @SignArgument $archivePath
        if ($LASTEXITCODE -ne 0) { throw 'signing hook failed' }
        $signed = $true
    }

    $binaryFinalHash = (Get-FileHash -LiteralPath $binaryPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $archiveHash = (Get-FileHash -LiteralPath $archivePath -Algorithm SHA256).Hash.ToLowerInvariant()
    $releaseMetadata = [ordered]@{
        schema = 1
        name = 'ttyd-rs'
        version = $version
        target = $targetTriple
        commit = $commit
        dirty = [bool]$dirty
        source_date_epoch = $sourceDateEpoch
        archive = $archiveName
        archive_sha256 = $archiveHash
        binary_sha256 = $binaryFinalHash
        signing = [ordered]@{
            signed = $signed
            hook_executed = [bool]$SignCommand
        }
    }
    $releaseMetadata | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $releaseMetadataPath -Encoding utf8NoBOM

    $archiveChecksum = "$((Get-FileHash -LiteralPath $archivePath -Algorithm SHA256).Hash.ToLowerInvariant())  $archiveName"
    $metadataChecksum = "$((Get-FileHash -LiteralPath $releaseMetadataPath -Algorithm SHA256).Hash.ToLowerInvariant())  $releaseMetadataName"
    @($archiveChecksum, $metadataChecksum) | Set-Content -LiteralPath $checksumsPath -Encoding ascii

    [pscustomobject]@{
        Archive = $archivePath
        ArchiveSHA256 = $archiveHash
        Metadata = $releaseMetadataPath
        Checksums = $checksumsPath
        Signed = $signed
    }
} finally {
    Pop-Location
}
