#!/usr/bin/env pwsh
#Requires -Version 7.4
<#
.SYNOPSIS
Render the Arch Linux jiffshot-bin PKGBUILD for the current workspace version.

.PARAMETER OutputPath
Destination path for the rendered PKGBUILD.

.PARAMETER Version
Expected release version; must match Cargo.toml (defaults to JIFFSHOT_VERSION).

.PARAMETER Sha256X64
SHA-256 hex digest for Devolutions.Jiffshot-linux-x64-<version>.tar.gz (or 'SKIP').

.PARAMETER Sha256Arm64
SHA-256 hex digest for Devolutions.Jiffshot-linux-arm64-<version>.tar.gz (or 'SKIP').

.PARAMETER TarballX64
Optional path to the x64 release tar.gz; its SHA-256 digest populates Sha256X64.

.PARAMETER TarballArm64
Optional path to the ARM64 release tar.gz; its SHA-256 digest populates Sha256Arm64.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string]$OutputPath,
    [string]$Version = $env:JIFFSHOT_VERSION,
    [string]$Sha256X64 = 'SKIP',
    [string]$Sha256Arm64 = 'SKIP',
    [string]$TarballX64,
    [string]$TarballArm64
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

Import-Module (Join-Path $PSScriptRoot 'JiffshotLinuxPackage.psm1') -Force

try {
    if ($TarballX64) {
        $Sha256X64 = Get-JiffshotSha256 -Path $TarballX64
    }
    if ($TarballArm64) {
        $Sha256Arm64 = Get-JiffshotSha256 -Path $TarballArm64
    }
    New-JiffshotArchPkgbuild -OutputPath $OutputPath -Version $Version `
        -Sha256X64 $Sha256X64 -Sha256Arm64 $Sha256Arm64
}
catch {
    [Console]::Error.WriteLine("Arch PKGBUILD rendering failed: $($_.Exception.Message)")
    exit 1
}
