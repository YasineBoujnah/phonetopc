param(
    [string]$InstallDir = "$env:LOCALAPPDATA\LANLink\bin",
    [switch]$AddFirewallRule,
    [switch]$CreateShortcuts,
    [switch]$SkipPath
)

$ErrorActionPreference = "Stop"

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$repoRoot = Split-Path -Parent $scriptDir

# Look for prebuilt binaries alongside this script (release zip) or in desktop\target\release.
$candidateDirs = @(
    $scriptDir,
    $repoRoot,
    (Join-Path $repoRoot "bin"),
    (Join-Path $repoRoot "desktop\target\release")
)

function Find-Binary([string]$name) {
    foreach ($dir in $candidateDirs) {
        $p = Join-Path $dir $name
        if (Test-Path $p) { return $p }
    }
    return $null
}

$cliSrc = Find-Binary "lanlink.exe"
$guiSrc = Find-Binary "lanlink-desktop.exe"

if (-not $cliSrc -and -not $guiSrc) {
    Write-Host "Prebuilt LANLink binaries not found. Attempting to build with cargo..."
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        throw "Neither prebuilt .exe binaries nor Rust 'cargo' were found. Download lanlink-windows-x64.zip from GitHub Actions/Releases or install Rust from https://rustup.rs/."
    }
    Push-Location (Join-Path $repoRoot "desktop")
    try {
        cargo build --release -p lanlink-cli --features desktop-clipboard
        cargo build --release -p lanlink-ui --features gui,tray
    } finally {
        Pop-Location
    }
    $cliSrc = Find-Binary "lanlink.exe"
    $guiSrc = Find-Binary "lanlink-desktop.exe"
}

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null

if ($cliSrc) {
    Copy-Item -Force $cliSrc (Join-Path $InstallDir "lanlink.exe")
    Write-Host "Installed: $(Join-Path $InstallDir 'lanlink.exe')"
}
if ($guiSrc) {
    Copy-Item -Force $guiSrc (Join-Path $InstallDir "lanlink-desktop.exe")
    Write-Host "Installed: $(Join-Path $InstallDir 'lanlink-desktop.exe')"
}

# Copy USB helper script if available.
$usbScript = Join-Path $scriptDir "usb-connect.ps1"
if (Test-Path $usbScript) {
    Copy-Item -Force $usbScript (Join-Path $InstallDir "usb-connect.ps1")
}

# Add install directory to user PATH (idempotent).
if (-not $SkipPath) {
    $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
    $parts = @()
    if ($userPath) { $parts = $userPath -split ";" | Where-Object { $_ -ne "" } }
    if ($parts -notcontains $InstallDir) {
        $newPath = ($parts + $InstallDir) -join ";"
        [Environment]::SetEnvironmentVariable("Path", $newPath, "User")
        $env:Path = "$env:Path;$InstallDir"
        Write-Host "Added $InstallDir to your user PATH (restart terminals to pick it up)."
    } else {
        Write-Host "$InstallDir is already in your user PATH."
    }
}

# Optionally add Windows Firewall rule for Wi-Fi mode (requires Admin).
if ($AddFirewallRule) {
    $isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    if ($isAdmin) {
        if (-not (Get-NetFirewallRule -DisplayName "LANLink Server (TCP 53317)" -ErrorAction SilentlyContinue)) {
            New-NetFirewallRule -DisplayName "LANLink Server (TCP 53317)" -Direction Inbound -Protocol TCP -LocalPort 53317 -Action Allow | Out-Null
        }
        if (-not (Get-NetFirewallRule -DisplayName "LANLink mDNS (UDP 5353)" -ErrorAction SilentlyContinue)) {
            New-NetFirewallRule -DisplayName "LANLink mDNS (UDP 5353)" -Direction Inbound -Protocol UDP -LocalPort 5353 -Action Allow | Out-Null
        }
        Write-Host "Configured Windows Firewall rules for TCP 53317 and UDP 5353."
    } else {
        Write-Warning "Not running as Administrator; skipping firewall rule. Run PowerShell as Admin and execute:"
        Write-Host '  New-NetFirewallRule -DisplayName "LANLink Server (TCP 53317)" -Direction Inbound -Protocol TCP -LocalPort 53317 -Action Allow'
        Write-Host '  New-NetFirewallRule -DisplayName "LANLink mDNS (UDP 5353)" -Direction Inbound -Protocol UDP -LocalPort 5353 -Action Allow'
    }
}

# Optionally create Desktop shortcuts.
if ($CreateShortcuts -and $guiSrc) {
    $desktop = [Environment]::GetFolderPath("Desktop")
    $wsh = New-Object -ComObject WScript.Shell

    $wifiShortcut = $wsh.CreateShortcut((Join-Path $desktop "LANLink Desktop.lnk"))
    $wifiShortcut.TargetPath = (Join-Path $InstallDir "lanlink-desktop.exe")
    $wifiShortcut.WorkingDirectory = $InstallDir
    $wifiShortcut.Description = "LANLink Desktop (Wi-Fi TLS + mDNS mode)"
    $wifiShortcut.Save()

    $usbShortcut = $wsh.CreateShortcut((Join-Path $desktop "LANLink Desktop (USB).lnk"))
    $usbShortcut.TargetPath = (Join-Path $InstallDir "lanlink-desktop.exe")
    $usbShortcut.Arguments = "--usb"
    $usbShortcut.WorkingDirectory = $InstallDir
    $usbShortcut.Description = "LANLink Desktop (USB ADB loopback mode)"
    $usbShortcut.Save()

    Write-Host "Created Desktop shortcuts for LANLink Desktop."
}

# Hint if ADB is missing (needed for USB mode).
if (-not (Get-Command adb -ErrorAction SilentlyContinue)) {
    Write-Host ""
    Write-Host "Tip: 'adb' is not installed in PATH. For USB cable mode, install Android Platform Tools:"
    Write-Host "  winget install Google.PlatformTools"
}

Write-Host ""
Write-Host "LANLink Windows installation complete!"
Write-Host "  Start GUI (Wi-Fi): lanlink-desktop"
Write-Host "  Start GUI (USB):   lanlink-desktop --usb"
Write-Host "  Start CLI (Wi-Fi): lanlink serve --mode wifi --port 53317"
Write-Host "  Start CLI (USB):   lanlink serve --mode usb --port 53317"
