param(
    [int]$Port = 53317,
    [ValidateSet("reverse", "forward")]
    [string]$Mode = "reverse"
)

$ErrorActionPreference = "Stop"

if (-not (Get-Command adb -ErrorAction SilentlyContinue)) {
    Write-Error "adb not found in PATH. Install Android platform-tools first."
}

$devices = adb devices | Select-String "\tdevice$"
if (-not $devices) {
    Write-Error "No authorized Android device found. Enable USB debugging and accept the prompt."
}

adb $Mode "tcp:$Port" "tcp:$Port"
Write-Host "OK: adb $Mode tcp:$Port tcp:$Port"
Write-Host "Phone can now connect directly to http://127.0.0.1:$Port (USB loopback mode)."
