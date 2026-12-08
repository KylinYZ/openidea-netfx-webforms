[CmdletBinding()]
param(
    [switch]$DebugBuild
)

$ErrorActionPreference = 'Stop'
$pluginRoot = Split-Path -Parent $PSScriptRoot
$repositoryRoot = Split-Path -Parent $pluginRoot
$cargoRoot = if ($env:CARGO_HOME) {
    [IO.Path]::GetFullPath($env:CARGO_HOME)
} else {
    Join-Path ([Environment]::GetFolderPath('UserProfile')) '.cargo'
}
$previousFlags = $env:CARGO_ENCODED_RUSTFLAGS
$flags = if (Test-Path Env:CARGO_ENCODED_RUSTFLAGS) {
    @($previousFlags -split [char]31 | Where-Object { $_.Length -gt 0 })
} else {
    @($env:RUSTFLAGS -split '\s+' | Where-Object { $_.Length -gt 0 })
}
$flags += @(
    "--remap-path-prefix=$cargoRoot=/cargo"
    "--remap-path-prefix=$repositoryRoot=/workspace"
)
$buildArgs = @('build', $pluginRoot)
if ($DebugBuild) {
    $buildArgs += '--debug'
}

try {
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    & openidea-plugin @buildArgs
    if ($LASTEXITCODE -ne 0) {
        throw 'Plugin build failed.'
    }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $previousFlags
}
