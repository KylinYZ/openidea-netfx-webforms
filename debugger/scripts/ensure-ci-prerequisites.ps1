[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateSet('Runtime', 'IisExpress', 'ReferenceAssemblies')]
    [string]$Component
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if ($env:OS -ne 'Windows_NT' -or -not $env:RUNNER_TEMP) {
    throw 'This prerequisite installer requires a Windows GitHub Actions runner.'
}

switch ($Component) {
    'Runtime' {
        $targets = @(
            @{ Architecture = 'x86'; InstallDir = (Join-Path ${env:ProgramFiles(x86)} 'dotnet') },
            @{ Architecture = 'x64'; InstallDir = (Join-Path $env:ProgramFiles 'dotnet') }
        )
        $missingTargets = @($targets | Where-Object {
            $runtimeRoot = Join-Path $_.InstallDir 'shared/Microsoft.NETCore.App'
            @(Get-ChildItem -LiteralPath $runtimeRoot -Directory -Filter '8.*' -ErrorAction SilentlyContinue).Count -eq 0
        })
        if ($missingTargets.Count -gt 0) {
            $installer = Join-Path $env:RUNNER_TEMP 'dotnet-install.ps1'
            Invoke-WebRequest 'https://dot.net/v1/dotnet-install.ps1' -OutFile $installer
            foreach ($target in $missingTargets) {
                & pwsh -NoProfile -File $installer -Runtime dotnet -Channel 8.0 -Architecture $target.Architecture -InstallDir $target.InstallDir
                if ($LASTEXITCODE -ne 0) { throw "$($target.Architecture) .NET 8 runtime installation failed." }
            }
        }
        foreach ($target in $targets) {
            $runtimeRoot = Join-Path $target.InstallDir 'shared/Microsoft.NETCore.App'
            if (@(Get-ChildItem -LiteralPath $runtimeRoot -Directory -Filter '8.*' -ErrorAction SilentlyContinue).Count -eq 0) {
                throw "$($target.Architecture) .NET 8 runtime is missing after installation."
            }
        }
    }
    'IisExpress' {
        $executables = @(
            (Join-Path $env:ProgramFiles 'IIS Express/iisexpress.exe'),
            (Join-Path ${env:ProgramFiles(x86)} 'IIS Express/iisexpress.exe')
        )
        if (@($executables | Where-Object { -not (Test-Path -LiteralPath $_ -PathType Leaf) }).Count -gt 0) {
            choco install iisexpress -y --no-progress
            if ($LASTEXITCODE -ne 0) { throw 'IIS Express installation failed.' }
        }
        foreach ($executable in $executables) {
            if (-not (Test-Path -LiteralPath $executable -PathType Leaf)) {
                throw "Missing IIS Express executable: $executable"
            }
        }
    }
    'ReferenceAssemblies' {
        $referenceRoot = Join-Path ${env:ProgramFiles(x86)} 'Reference Assemblies/Microsoft/Framework/.NETFramework'
        foreach ($framework in @(@{ Tfm = 'net45'; Version = 'v4.5' }, @{ Tfm = 'net48'; Version = 'v4.8' })) {
            $destination = Join-Path $referenceRoot $framework.Version
            if (-not (Test-Path -LiteralPath (Join-Path $destination 'mscorlib.dll') -PathType Leaf)) {
                $package = Join-Path $env:RUNNER_TEMP "reference-assemblies-$($framework.Tfm).zip"
                $expanded = Join-Path $env:RUNNER_TEMP "reference-assemblies-$($framework.Tfm)"
                Invoke-WebRequest "https://www.nuget.org/api/v2/package/Microsoft.NETFramework.ReferenceAssemblies.$($framework.Tfm)/1.0.3" -OutFile $package
                Expand-Archive -LiteralPath $package -DestinationPath $expanded -Force
                $source = Join-Path $expanded "build/.NETFramework/$($framework.Version)"
                if (-not (Test-Path -LiteralPath (Join-Path $source 'mscorlib.dll') -PathType Leaf)) {
                    throw "Reference assembly package is incomplete: $($framework.Tfm)"
                }
                New-Item -ItemType Directory -Path $destination -Force | Out-Null
                Get-ChildItem -LiteralPath $source -Force | Copy-Item -Destination $destination -Recurse -Force
            }
            if (-not (Test-Path -LiteralPath (Join-Path $destination 'mscorlib.dll') -PathType Leaf)) {
                throw "Missing reference assemblies: $($framework.Version)"
            }
        }
    }
}
