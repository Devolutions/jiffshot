#Requires -Version 7.4
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$script:CratesIoSource = 'registry+https://github.com/rust-lang/crates.io-index'

# Returns the release version that Cargo.toml pins exactly for both crates and
# that Cargo.lock resolves from crates.io.
function Get-JiffshotRustoloniaVersion {
    param([Parameter(Mandatory)][string]$Manifest)

    $text = Get-Content -LiteralPath $Manifest -Raw
    $versions = foreach ($crate in 'rustolonia', 'rustolonia-sys') {
        $line = [regex]::Match($text, "(?m)^$crate\s*=\s*\{[^\r\n]+\}")
        if (-not $line.Success -or
            $line.Value -match '\b(git|path|registry)\s*=' -or
            $line.Value -notmatch 'version\s*=\s*"=(?<version>\d+\.\d+\.\d+)"') {
            throw "$crate must pin an exact crates.io release (version = `"=X.Y.Z`") in $Manifest"
        }
        $Matches['version']
    }
    if ($versions[0] -cne $versions[1]) {
        throw 'rustolonia and rustolonia-sys must pin the same release version'
    }
    $version = $versions[0]

    $lock = Get-Content -LiteralPath (Join-Path (Split-Path -Parent $Manifest) 'Cargo.lock') -Raw
    foreach ($crate in 'rustolonia', 'rustolonia-sys') {
        $package = [regex]::Match($lock, "(?ms)^\[\[package\]\]\r?\nname = `"$crate`"\r?\n(.*?)(?=^\[\[package\]\]|\z)")
        if (-not $package.Success -or
            $package.Groups[1].Value -notmatch "(?m)^version = `"$([regex]::Escape($version))`"\r?$" -or
            $package.Groups[1].Value -notmatch "(?m)^source = `"$([regex]::Escape($script:CratesIoSource))`"\r?$" -or
            $package.Groups[1].Value -notmatch '(?m)^checksum = "[a-f0-9]{64}"\r?$') {
            throw "$crate in Cargo.lock does not resolve the $version crates.io release"
        }
    }
    $version
}

# Lists the packages Cargo resolves for the manifest, downloading them if needed.
function Get-JiffshotCargoPackages {
    param([Parameter(Mandatory)][string]$Manifest)

    $metadata = & cargo metadata --format-version 1 --locked --manifest-path $Manifest
    if ($LASTEXITCODE -ne 0) { throw "cargo metadata failed for $Manifest" }
    ($metadata -join "`n" | ConvertFrom-Json).packages
}

# Returns the Rustolonia source commit that the Cargo.lock-resolved crates were
# published from, as recorded in their .cargo_vcs_info.json.
function Get-JiffshotRustoloniaRevision {
    param([Parameter(Mandatory)][string]$Manifest)

    $version = Get-JiffshotRustoloniaVersion -Manifest $Manifest
    $packages = Get-JiffshotCargoPackages -Manifest $Manifest
    $revisions = foreach ($crate in 'rustolonia', 'rustolonia-sys') {
        $package = @($packages | Where-Object {
            $_.name -ceq $crate -and $_.version -ceq $version -and $_.source -ceq $script:CratesIoSource
        })
        if ($package.Count -ne 1) {
            throw "Cargo does not resolve $crate $version from crates.io"
        }
        $vcsInfo = Join-Path (Split-Path -Parent $package[0].manifest_path) '.cargo_vcs_info.json'
        if (-not (Test-Path -LiteralPath $vcsInfo -PathType Leaf)) {
            throw "$crate $version was published without its source revision"
        }
        $git = (Get-Content -LiteralPath $vcsInfo -Raw | ConvertFrom-Json).PSObject.Properties['git']
        $revision = if ($git) { $git.Value.PSObject.Properties['sha1']?.Value }
        if ($revision -cnotmatch '^[a-f0-9]{40}$') {
            throw "$crate $version does not record a valid source revision"
        }
        $revision
    }
    if ($revisions[0] -cne $revisions[1]) {
        throw 'rustolonia and rustolonia-sys must be published from the same source revision'
    }
    $revisions[0]
}

function Save-JiffshotRustoloniaAsset {
    param(
        [Parameter(Mandatory)][uri]$Uri,
        [Parameter(Mandatory)][string]$Destination
    )

    $maxAttempts = 3
    for ($attempt = 1; $attempt -le $maxAttempts; $attempt++) {
        $request = [System.UriBuilder]::new($Uri)
        $query = $request.Query.TrimStart('?')
        # A cached GitHub redirect can contain an expired release-asset token.
        $nonce = "jiffshot_download=$([guid]::NewGuid().ToString('N'))"
        $request.Query = if ($query) { "$query&$nonce" } else { $nonce }
        try {
            Invoke-WebRequest -Uri $request.Uri -OutFile $Destination -ErrorAction Stop
            return
        } catch {
            $exception = $_.Exception
            $transient = $exception -is [System.OperationCanceledException]
            $reason = $exception.GetType().Name
            if ($exception -is [System.Net.Http.HttpRequestException]) {
                $status = $exception.StatusCode
                if ($null -ne $status) { $reason = "HTTP $([int]$status)" }
                $transient = $null -eq $status -or [int]$status -in 408, 429, 618 -or
                    ([int]$status -ge 500 -and [int]$status -le 599)
            }
            if (-not $transient -or $attempt -eq $maxAttempts) {
                throw
            }
            $delay = 2 * $attempt
            Write-Warning "Rustolonia asset download failed ($reason, attempt $attempt/$maxAttempts); retrying in $delay seconds."
            Start-Sleep -Seconds $delay
        }
    }
}

function Expand-JiffshotRustoloniaHost {
    param(
        [Parameter(Mandatory)][string]$Archive,
        [Parameter(Mandatory)][string]$Destination,
        [Parameter(Mandatory)][string]$Version,
        [Parameter(Mandatory)][string]$Rid,
        [Parameter(Mandatory)][ValidateSet('Shared', 'Static')][string]$Linkage
    )

    $checksum = Get-Content -LiteralPath "$Archive.sha256" -Raw
    $actual = (Get-FileHash -LiteralPath $Archive -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($checksum -cnotmatch '^([a-f0-9]{64})\s+' -or $Matches[1] -cne $actual) {
        throw "Rustolonia archive checksum mismatch: $Archive"
    }
    if (Test-Path -LiteralPath $Destination) {
        throw "Host destination already exists; choose a fresh directory: $Destination"
    }
    [void][IO.Directory]::CreateDirectory($Destination)
    & tar -xzf $Archive -C $Destination
    if ($LASTEXITCODE -ne 0) { throw "Cannot extract Rustolonia host: $Archive" }
    $manifest = Get-Content -LiteralPath (Join-Path $Destination 'host-manifest.json') -Raw | ConvertFrom-Json
    if ($manifest.version -cne $Version -or $manifest.rid -cne $Rid -or $manifest.linkage -cne $Linkage -or
        $manifest.abiFingerprint -notmatch '^[a-f0-9]{64}$') {
        throw "Rustolonia host version, RID, linkage or ABI manifest is invalid for $Version / $Rid / $Linkage"
    }
}

Export-ModuleMember -Function Get-JiffshotRustoloniaRevision, Get-JiffshotRustoloniaVersion, Save-JiffshotRustoloniaAsset, Expand-JiffshotRustoloniaHost
