# Builds every plugin in plugins/, packages it to target/packages/*.mplug and updates marketplace/index.json.
# Packages are signed when MONITORLY_PLUGIN_SIGNING_KEY holds a private key (see `pack keygen`).
# Usage: scripts/build-plugins.ps1 [plugin ...]
param([Parameter(ValueFromRemainingArguments)][string[]]$Plugins)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$baseUrl = if ($env:MONITORLY_PLUGIN_BASE_URL) { $env:MONITORLY_PLUGIN_BASE_URL } else { 'https://github.com/Domin-Studio/Monitorly/releases/download/plugins-v1' }
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
$out = Join-Path $target 'packages'
$saved = $env:RUSTFLAGS, $env:CARGO_TARGET_DIR

function Invoke-Native([string]$Exe, [string[]]$Arguments) {
    & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Exe failed with exit code $LASTEXITCODE" }
}

Push-Location $root
try {
    if (-not $Plugins) {
        $Plugins = Get-ChildItem plugins -Directory | Where-Object { Test-Path (Join-Path $_.FullName 'manifest.json') } | ForEach-Object Name
        # A full build must not index packages of plugins that no longer exist.
        if (Test-Path $out) { Remove-Item $out -Recurse -Force }
    }
    # Absolute build paths would end up in panic messages and make the output depend on the machine.
    $env:RUSTFLAGS = "--remap-path-prefix=$root=/monitorly --remap-path-prefix=$cargoHome=/cargo"
    $env:CARGO_TARGET_DIR = Join-Path $target 'guests'
    $packages = $Plugins | ForEach-Object { '-p'; $_ }
    Invoke-Native cargo (@('build', '--locked', '--manifest-path', 'plugins/Cargo.toml', '--release', '--target', 'wasm32-unknown-unknown') + $packages)

    $env:RUSTFLAGS = $saved[0]
    $env:CARGO_TARGET_DIR = $target
    Invoke-Native cargo @('build', '-p', 'monitorly-plugins', '--example', 'pack')
    $pack = Join-Path $target 'debug/examples/pack'
    foreach ($p in $Plugins) {
        $wasm = Join-Path $target "guests/wasm32-unknown-unknown/release/$($p.Replace('-', '_')).wasm"
        Invoke-Native $pack @('build', '--dir', "plugins/$p", '--wasm', $wasm, '--out', $out)
    }
    Invoke-Native $pack @('index', '--packages', $out, '--out', 'marketplace/index.json', '--base-url', $baseUrl)
}
finally {
    $env:RUSTFLAGS, $env:CARGO_TARGET_DIR = $saved
    Pop-Location
}
