#!/usr/bin/env pwsh
<#
.SYNOPSIS
Builds Jiffshot for the browser into crates/jiffshot-web/www.

.DESCRIPTION
Compiles jiffshot-web for wasm32-unknown-unknown and runs wasm-bindgen to
write www/pkg. The wasm-bindgen CLI must match the wasm-bindgen crate in
Cargo.lock; install it with:

    cargo install wasm-bindgen-cli --version 0.2.130 --locked

wasm-opt (Binaryen) shrinks the module when it is on PATH.

.PARAMETER Debug
Builds without optimizations.

.PARAMETER Serve
Serves www on http://localhost:<Port> after building (needs Python).
#>
param(
    [switch] $Debug,
    [switch] $Serve,
    [int] $Port = 8080
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$crate = $PSScriptRoot
$root = (Resolve-Path (Join-Path $crate '../..')).Path
$www = Join-Path $crate 'www'
$pkg = Join-Path $www 'pkg'
$buildProfile = if ($Debug) { 'debug' } else { 'release' }

$expected = (Select-String -Path (Join-Path $root 'Cargo.lock') -Pattern '^name = "wasm-bindgen"$' -Context 0, 1 |
    Select-Object -First 1).Context.PostContext[0] -replace '^version = "(.*)"$', '$1'
if (-not (Get-Command wasm-bindgen -ErrorAction SilentlyContinue)) {
    throw "wasm-bindgen not found. Install it with: cargo install wasm-bindgen-cli --version $expected --locked"
}
$installed = (wasm-bindgen --version) -replace '^wasm-bindgen ', ''
if ($installed -ne $expected) {
    throw "wasm-bindgen $installed does not match the crate's $expected. Run: cargo install wasm-bindgen-cli --version $expected --locked"
}

$cargoArgs = @('build', '--locked', '-p', 'jiffshot-web', '--target', 'wasm32-unknown-unknown')
if (-not $Debug) { $cargoArgs += '--release' }
Push-Location $root
try {
    & cargo @cargoArgs
    if ($LASTEXITCODE) { throw "cargo build failed ($LASTEXITCODE)" }
} finally {
    Pop-Location
}

$wasm = Join-Path $root "target/wasm32-unknown-unknown/$buildProfile/jiffshot_web.wasm"
if (Test-Path $pkg) { Remove-Item -Recurse -Force $pkg }
& wasm-bindgen --target web --no-typescript --out-dir $pkg $wasm
if ($LASTEXITCODE) { throw "wasm-bindgen failed ($LASTEXITCODE)" }

$module = Join-Path $pkg 'jiffshot_web_bg.wasm'
if (-not $Debug -and (Get-Command wasm-opt -ErrorAction SilentlyContinue)) {
    & wasm-opt -O3 --enable-bulk-memory --enable-nontrapping-float-to-int -o $module $module
    if ($LASTEXITCODE) { throw "wasm-opt failed ($LASTEXITCODE)" }
}
'{0} ({1:N1} MB)' -f $module, ((Get-Item $module).Length / 1MB)

if ($Serve) {
    $python = Get-Command python3, python -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $python) { throw 'Serving needs Python; serve www with any static file server instead.' }
    "Serving $www on http://localhost:$Port"
    & $python.Source -m http.server $Port --bind 127.0.0.1 --directory $www
}
