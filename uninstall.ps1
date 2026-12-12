$ErrorActionPreference = "Stop"

$InstallDir = Join-Path $env:LOCALAPPDATA "Kromabay"
$StartMenuShortcut = Join-Path (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs") "Kromabay.lnk"
$DesktopShortcut = Join-Path ([Environment]::GetFolderPath("Desktop")) "Kromabay.lnk"

if (Test-Path $StartMenuShortcut) { Remove-Item $StartMenuShortcut -Force }
if (Test-Path $DesktopShortcut) { Remove-Item $DesktopShortcut -Force }
if (Test-Path $InstallDir) { Remove-Item -Recurse -Force $InstallDir }

$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
if ($UserPath) {
    $Filtered = ($UserPath.Split(";") | Where-Object { $_ -ne "" -and $_ -ne $InstallDir }) -join ";"
    [Environment]::SetEnvironmentVariable("Path", $Filtered, "User")
}

Write-Host "Kromabay has been removed from your system." -ForegroundColor Green
