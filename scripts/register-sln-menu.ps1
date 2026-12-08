<#
.SYNOPSIS
Registers the Open Solution in OpenIDEA Explorer menu for .sln files.
.DESCRIPTION
Installs a per-user launcher and Explorer menu without requiring administrator privileges.
.PARAMETER Uninstall
Removes the menu and its launcher for the current user.
.PARAMETER OpenIdeaPath
Path to openidea.exe. If omitted, common installation paths, uninstall entries, and PATH are checked.
.PARAMETER MenuLabel
Text displayed in the Explorer context menu.
.EXAMPLE
.\register-sln-menu.ps1
.EXAMPLE
.\register-sln-menu.ps1 -OpenIdeaPath 'C:\Program Files\OpenIDEA\openidea.exe' -MenuLabel 'Open in OpenIDEA'
.EXAMPLE
.\register-sln-menu.ps1 -Uninstall
#>
[CmdletBinding()]
param(
    [switch]$Uninstall,
    [string]$OpenIdeaPath,
    [string]$MenuLabel = 'Open Solution in OpenIDEA'
)

$ErrorActionPreference = 'Stop'
$menuKey = 'HKCU:\Software\Classes\SystemFileAssociations\.sln\shell\OpenWithOpenIDEA'
$helperDirectory = Join-Path $env:LOCALAPPDATA 'ai.l0ng.openidea\scripts'
$helperPath = Join-Path $helperDirectory 'open-sln-in-openidea.ps1'

if ($Uninstall) {
    if (Test-Path -LiteralPath $menuKey) {
        Remove-Item -LiteralPath $menuKey -Recurse -Force
    }
    if (Test-Path -LiteralPath $helperPath) {
        Remove-Item -LiteralPath $helperPath -Force
    }
    return
}

if ($PSBoundParameters.ContainsKey('OpenIdeaPath')) {
    $candidates = @($OpenIdeaPath)
} else {
    $candidates = @(
        foreach ($baseDirectory in @($env:LOCALAPPDATA, $env:ProgramFiles, ${env:ProgramFiles(x86)}, $env:ProgramW6432)) {
            if ($baseDirectory) {
                Join-Path $baseDirectory 'OpenIDEA\openidea.exe'
            }
        }
        Join-Path $env:LOCALAPPDATA 'Programs\OpenIDEA\openidea.exe'

        foreach ($hive in @('HKCU:', 'HKLM:')) {
            foreach ($subkey in @('Software\Microsoft\Windows\CurrentVersion\Uninstall', 'Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall')) {
                $uninstallKey = Join-Path $hive $subkey
                foreach ($entryKey in Get-ChildItem -LiteralPath $uninstallKey -ErrorAction SilentlyContinue) {
                    $entry = Get-ItemProperty -LiteralPath $entryKey.PSPath -ErrorAction SilentlyContinue
                    if ($entry.DisplayName -notlike '*OpenIDEA*') {
                        continue
                    }
                    if ($entry.InstallLocation) {
                        $location = [Environment]::ExpandEnvironmentVariables($entry.InstallLocation.Trim().Trim('"'))
                        Join-Path $location 'openidea.exe' -ErrorAction SilentlyContinue
                    }
                    if ($entry.DisplayIcon -match '^\s*(?:"(?<path>[^"]+)"|(?<path>.*?))(?:\s*,\s*-?\d+)?\s*$') {
                        [Environment]::ExpandEnvironmentVariables($Matches['path'].Trim())
                    }
                }
            }
        }

        (Get-Command openidea.exe -CommandType Application -ErrorAction SilentlyContinue).Path
    )
}

$openIdeaExe = $null
foreach ($candidate in $candidates) {
    if ([string]::IsNullOrWhiteSpace($candidate)) {
        continue
    }
    $item = Get-Item -LiteralPath $candidate -Force -ErrorAction SilentlyContinue
    if ($item -is [System.IO.FileInfo] -and $item.Name -ieq 'openidea.exe') {
        $openIdeaExe = $item.FullName
        break
    }
}
if (-not $openIdeaExe) {
    throw 'Could not find a valid openidea.exe. Supply its path with -OpenIdeaPath.'
}

$helperTemplate = @'
param([Parameter(Mandatory)][string]$SlnPath)

$ErrorActionPreference = 'Stop'
$OpenIdeaExe = '__OPENIDEA_EXE__'
$resolved = (Resolve-Path -LiteralPath $SlnPath).ProviderPath
$dir = Split-Path -Parent $resolved
$quotedDirectory = '"{0}"' -f ($dir -replace '(\\+)$', '$1$1')
$quotedSolution = '"{0}"' -f $resolved
Start-Process -FilePath $OpenIdeaExe -ArgumentList @($quotedDirectory, '--file', $quotedSolution)
'@
$escapedExe = $openIdeaExe -replace "['\u2018\u2019\u201A\u201B]", '$0$0'
$helperSource = $helperTemplate.Replace('__OPENIDEA_EXE__', $escapedExe)
New-Item -Path $helperDirectory -ItemType Directory -Force | Out-Null
[IO.File]::WriteAllText($helperPath, $helperSource, [Text.UTF8Encoding]::new($true))

$commandKey = Join-Path $menuKey 'command'
$command = 'powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -File "{0}" "%1"' -f $helperPath
New-Item -Path $commandKey -Force | Out-Null
Set-Item -LiteralPath $menuKey -Value $MenuLabel
New-ItemProperty -LiteralPath $menuKey -Name Icon -PropertyType String -Value ('"{0}",0' -f $openIdeaExe) -Force | Out-Null
Set-Item -LiteralPath $commandKey -Value $command
