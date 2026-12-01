#!/usr/bin/env pwsh
#Requires -Version 7.4
<#
.SYNOPSIS
Assert the architecture of every installed ELF binary after installation.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateSet('x64', 'arm64', IgnoreCase = $false)]
    [string]$Arch,
    [string]$RuntimeDir = '/usr/lib/jiffshot',
    [string]$BinDir = '/usr/bin',
    [switch]$StaticHost
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

Import-Module (Join-Path $PSScriptRoot 'JiffshotLinuxPackage.psm1') -Force

$runtimeFiles = if ($StaticHost) { @('jiffshot') } else { (Get-JiffshotPackageInfo).RuntimeFiles }
$cliBinary = Join-Path $BinDir 'jiffshot-cli'
"Installed runtime: Linux $((Confirm-JiffshotBuild -BuildDir $RuntimeDir -Arch $Arch -RuntimeFiles $runtimeFiles -CliBinary $cliBinary).Name)"
