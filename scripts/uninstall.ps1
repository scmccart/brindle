# Removes what install.ps1, or a release's one-command install.ps1
# (scripts/get.ps1), installed: the Start Menu shortcut, the three binaries,
# this script's installed copy and the PATH entry. Your config in
# %APPDATA%\brindle and session state in %LOCALAPPDATA%\brindle are kept.
#
# Quit Brindle first. The terminal server is stopped, which ends its sessions,
# so with any running it asks first: -Force doesn't ask, and -KeepServer
# leaves the server and its sessions running.
#
# The copy an install leaves beside brindle.exe removes that install. A copy
# beside a brindle.exe that no installer put there (WinGet's, or an unpacked
# zip's) removes nothing unless given -Prefix.
#
#   scripts/uninstall.ps1
#   scripts/uninstall.ps1 -Prefix D:\Tools\brindle
#   powershell -ExecutionPolicy Bypass -File "$env:LOCALAPPDATA\Programs\brindle\uninstall.ps1"

param(
    [string]$Prefix,
    [switch]$Force,
    [switch]$KeepServer
)

$ErrorActionPreference = 'Stop'
if (-not $Prefix) {
    if (Test-Path -LiteralPath (Join-Path $PSScriptRoot '.brindle-install')) {
        $Prefix = $PSScriptRoot
    } elseif (Test-Path -LiteralPath (Join-Path $PSScriptRoot 'brindle.exe')) {
        throw "uninstall: $PSScriptRoot wasn't installed by Brindle's install scripts, so nothing was removed. For a WinGet install, run: winget uninstall scmccart.brindle. To remove the files here anyway, pass -Prefix '$PSScriptRoot'"
    } else {
        $Prefix = Join-Path $env:LOCALAPPDATA 'Programs\brindle'
    }
}
$Prefix = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Prefix).TrimEnd('\')
$exe = Join-Path $Prefix 'brindle.exe'

if (Get-Process brindle -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }) {
    throw "uninstall: Brindle is running from $Prefix. Quit it, then run this again; nothing was removed"
}

if (-not $KeepServer) {
    $helper = Join-Path $Prefix 'brindle-remote.exe'
    if (Test-Path -LiteralPath $helper) {
        $sessions = @(& $helper list | Where-Object { $_ })
        if ($LASTEXITCODE) { throw "uninstall: can't ask the terminal server for its sessions; nothing was removed. -KeepServer uninstalls without stopping it" }
        if ($sessions.Count -and -not $Force) {
            $what = if ($sessions.Count -eq 1) { '1 session' } else { "$($sessions.Count) sessions" }
            $answer = $null
            if ([Environment]::UserInteractive -and -not [Console]::IsInputRedirected) {
                try { $answer = Read-Host "Uninstalling stops the terminal server and ends $what running in it. Continue? [y/N]" } catch {}
            }
            if ($null -eq $answer) {
                throw "uninstall: $what still running, and there is no one to ask; nothing was removed. -Force ends them, -KeepServer leaves them running"
            }
            if ($answer -notmatch '^\s*(y|yes)\s*$') { throw 'uninstall: cancelled; nothing was removed' }
        }
        & $helper stop
        if ($LASTEXITCODE) { throw "uninstall: brindle-remote stop failed; nothing was removed. -KeepServer uninstalls without stopping the server" }
        # The tray exits by itself once it has found no server for 15 s. It
        # runs from a copy whose path names the server it belongs to.
        $trayDir = if ($env:BRINDLE_SERVER_DIR) { Join-Path $env:BRINDLE_SERVER_DIR 'tray' } else { Join-Path $env:LOCALAPPDATA 'brindle\tray' }
        $tray = Join-Path $trayDir 'brindle.exe'
        $deadline = (Get-Date).AddSeconds(20)
        while ($trays = @(Get-Process brindle -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $tray })) {
            if ((Get-Date) -gt $deadline) {
                $trays | Stop-Process -Force -Confirm:$false -ErrorAction SilentlyContinue
                $trays | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue
                break
            }
            Start-Sleep -Milliseconds 250
        }
    } else {
        Write-Warning "uninstall: no brindle-remote.exe in $Prefix, so a terminal server that is running wasn't stopped"
    }
}

if (Test-Path -LiteralPath $exe) {
    # brindle.exe is a GUI program, so PowerShell waits for it (before its
    # file is removed below), and sets $LASTEXITCODE, only when its output
    # is piped.
    & $exe --uninstall-desktop | Write-Host
    if ($LASTEXITCODE) { throw 'uninstall: brindle --uninstall-desktop failed' }
} else {
    # Without the binary, remove the shortcut it would have (see src/desktop.rs).
    Remove-Item (Join-Path ([Environment]::GetFolderPath('Programs')) 'Brindle.lnk') -Force -ErrorAction SilentlyContinue
}

foreach ($name in 'brindle.exe', 'brindle-remote.exe', 'brindle-remote-linux-x86_64', 'uninstall.ps1', '.brindle-install') {
    foreach ($file in (Join-Path $Prefix $name), (Join-Path $Prefix "$name.old")) {
        if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file -Force }
    }
}
if ((Test-Path -LiteralPath $Prefix) -and -not (Get-ChildItem -LiteralPath $Prefix -Force)) { Remove-Item -LiteralPath $Prefix }

$path = [Environment]::GetEnvironmentVariable('Path', 'User')
$entries = @($path -split ';' | Where-Object { $_ })
if ($entries -contains $Prefix) {
    [Environment]::SetEnvironmentVariable('Path', (($entries | Where-Object { $_ -ne $Prefix }) -join ';'), 'User')
    Write-Output "removed $Prefix from your user PATH"
}
Write-Output "uninstalled Brindle from $Prefix"
