param(
    [Parameter(Mandatory)]
    [string] $Archive
)

$ErrorActionPreference = 'Stop'
$pluginRoot = Split-Path -Parent $PSScriptRoot
$repoLicense = Join-Path (Split-Path -Parent $pluginRoot) 'LICENSE'
$projectLicense = Join-Path $pluginRoot 'LICENSE'
if ((Get-FileHash -LiteralPath $projectLicense).Hash -ne (Get-FileHash -LiteralPath $repoLicense).Hash) {
    throw 'The plugin MIT license must match the repository LICENSE.'
}

$packagePath = (Resolve-Path -LiteralPath $Archive).Path
$package = [IO.Compression.ZipFile]::OpenRead($packagePath)
try {
    foreach ($name in @('LICENSE', 'LICENSE.txt', 'NOTICE')) {
        $entry = $package.GetEntry($name)
        if ($null -eq $entry) {
            throw "Plugin archive is missing $name."
        }

        $stream = $entry.Open()
        try {
            $actualHash = (Get-FileHash -InputStream $stream).Hash
        } finally {
            $stream.Dispose()
        }
        $expectedHash = (Get-FileHash -LiteralPath (Join-Path $pluginRoot $name)).Hash
        if ($actualHash -ne $expectedHash) {
            throw "Plugin archive entry $name differs from the source file."
        }
    }
} finally {
    $package.Dispose()
}

Write-Host 'Verified LICENSE, LICENSE.txt and NOTICE in the plugin archive.'
