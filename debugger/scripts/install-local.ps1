[CmdletBinding()]
param(
    [ValidateSet('Release')]
    [string]$Configuration = 'Release',
    [switch]$SkipOpenIdeaTools,
    [switch]$SkipGlobalTool
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Invoke-DotNet {
    param([string[]]$Arguments)
    & dotnet @Arguments
    if ($LASTEXITCODE -ne 0) { throw "dotnet $($Arguments -join ' ') failed (exit $LASTEXITCODE)." }
}

function Assert-NoReparsePoint {
    param([string]$Path)
    $cursor = [IO.Path]::GetFullPath($Path)
    while ($cursor) {
        if (Test-Path -LiteralPath $cursor) {
            $item = Get-Item -LiteralPath $cursor -Force
            if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) {
                throw "Refusing linked installation/staging path: $cursor"
            }
        }
        $cursor = [IO.Path]::GetDirectoryName($cursor)
    }
}

function Reset-TargetDirectory {
    param([string]$Path, [string]$ExpectedPath)
    $absolute = [IO.Path]::GetFullPath($Path).TrimEnd('\', '/')
    $expected = [IO.Path]::GetFullPath($ExpectedPath).TrimEnd('\', '/')
    if (-not [string]::Equals($absolute, $expected, [StringComparison]::OrdinalIgnoreCase)) {
        throw "Unexpected cleanup target: $absolute"
    }
    Assert-NoReparsePoint $absolute
    if (Test-Path -LiteralPath $absolute) {
        $linkedChild = Get-ChildItem -LiteralPath $absolute -Force -Recurse |
            Where-Object { $_.Attributes -band [IO.FileAttributes]::ReparsePoint } |
            Select-Object -First 1
        if ($linkedChild) { throw "Refusing cleanup containing linked entry: $($linkedChild.FullName)" }
        Remove-Item -LiteralPath $absolute -Recurse -Force
    }
    New-Item -ItemType Directory -Path $absolute -Force | Out-Null
}

function Assert-Bundle {
    param([string]$Directory)
    foreach ($relative in @('netfxdbg.exe', 'engines/x86/NetFxDbg.Engine.exe', 'engines/x64/NetFxDbg.Engine.exe')) {
        if (-not (Test-Path -LiteralPath (Join-Path $Directory $relative) -PathType Leaf)) {
            throw "Incomplete Release bundle: $Directory/$relative"
        }
    }
}

function Assert-Version {
    param([string]$Executable)
    $version = & $Executable --version
    if ($LASTEXITCODE -ne 0 -or "$version".Trim() -ne "netfxdbg $packageVersion") {
        throw "Version check failed for ${Executable}: $version"
    }
    Write-Host "  $Executable -> $version"
}

if ($env:OS -ne 'Windows_NT') { throw 'This installer requires Windows.' }
Get-Command dotnet -ErrorAction Stop | Out-Null
$repoRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$project = Join-Path $repoRoot 'debugger/src/NetFxDbg.Cli/NetFxDbg.Cli.csproj'
$packageVersion = ([xml](Get-Content -LiteralPath $project -Raw)).Project.PropertyGroup.Version | Where-Object { $_ } | Select-Object -First 1
if (-not $packageVersion) { throw 'CLI project Version is missing.' }
$publishDir = Join-Path $repoRoot 'dist/netfxdbg'
$nupkgDir = Join-Path $repoRoot 'dist/nupkg'
$openIdeaBin = Join-Path $env:LOCALAPPDATA 'ai.l0ng.openidea/tools/netfxdbg/bin'
$globalBin = Join-Path $env:USERPROFILE '.dotnet/tools'

Write-Host '[1/4] Publish Release CLI and x86/x64 engines'
Reset-TargetDirectory $publishDir (Join-Path $repoRoot 'dist/netfxdbg')
Invoke-DotNet @('publish', $project, '-c', $Configuration, '--self-contained', 'false', '-o', $publishDir, '--nologo', '-warnaserror')
Assert-Bundle $publishDir
Assert-Version (Join-Path $publishDir 'netfxdbg.exe')

Write-Host '[2/4] Install OpenIDEA tool bundle'
if (-not $SkipOpenIdeaTools) {
    Reset-TargetDirectory $openIdeaBin (Join-Path $env:LOCALAPPDATA 'ai.l0ng.openidea/tools/netfxdbg/bin')
    Get-ChildItem -LiteralPath $publishDir -Force | Copy-Item -Destination $openIdeaBin -Recurse -Force
    Assert-Bundle $openIdeaBin
    Assert-Version (Join-Path $openIdeaBin 'netfxdbg.exe')
}

Write-Host '[3/4] Pack local NuGet Global Tool'
Reset-TargetDirectory $nupkgDir (Join-Path $repoRoot 'dist/nupkg')
Invoke-DotNet @('pack', $project, '-c', $Configuration, '-o', $nupkgDir, '--nologo', '-warnaserror')
$package = Join-Path $nupkgDir "netfxdbg.$packageVersion.nupkg"
if (-not (Test-Path -LiteralPath $package -PathType Leaf)) { throw "Missing package: $package" }
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [IO.Compression.ZipFile]::OpenRead($package)
try {
    foreach ($arch in @('x86', 'x64')) {
        if (-not $archive.GetEntry("tools/net8.0/any/engines/$arch/NetFxDbg.Engine.exe")) {
            throw "Package is missing the $arch engine."
        }
    }
} finally { $archive.Dispose() }

Write-Host '[4/4] Install clean Global Tool and check PATH'
if (-not $SkipGlobalTool) {
    Assert-NoReparsePoint $globalBin
    $tools = & dotnet tool list -g
    if ($LASTEXITCODE -ne 0) { throw 'Cannot list global tools.' }
    if ($tools | Where-Object { $_ -match '^netfxdbg\s' }) {
        Invoke-DotNet @('tool', 'uninstall', '-g', 'netfxdbg')
    }
    Invoke-DotNet @('tool', 'install', '-g', '--add-source', $nupkgDir, 'netfxdbg', '--version', $packageVersion, '--no-cache')
    $expectedShim = Join-Path $globalBin 'netfxdbg.exe'
    $command = Get-Command netfxdbg -ErrorAction Stop
    if (-not [string]::Equals($command.Source, $expectedShim, [StringComparison]::OrdinalIgnoreCase)) {
        throw "PATH resolves to $($command.Source); expected $expectedShim. Put $globalBin on PATH and remove conflicting aliases/shims."
    }
    $storeBundle = Join-Path $globalBin ".store/netfxdbg/$packageVersion/netfxdbg/$packageVersion/tools/net8.0/any"
    foreach ($arch in @('x86', 'x64')) {
        if (-not (Test-Path -LiteralPath (Join-Path $storeBundle "engines/$arch/NetFxDbg.Engine.exe") -PathType Leaf)) {
            throw "Installed Global Tool is missing the $arch engine."
        }
    }
    Assert-Version $expectedShim
}

Write-Host "Release staging: $publishDir"
Write-Host "NuGet package:   $package"
if (-not $SkipOpenIdeaTools) { Write-Host "OpenIDEA tools:  $openIdeaBin" }
if (-not $SkipGlobalTool) { Write-Host "Global Tool:     $expectedShim"; Write-Host "Tool payload:    $storeBundle" }
Write-Host 'Installation complete.'
