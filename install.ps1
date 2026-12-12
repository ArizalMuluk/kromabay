# ==============================================================================
# Kromabay Windows Installer (PowerShell)
# Installs `kromabay.exe`, adds it to User PATH, and creates Start Menu and
# Desktop shortcuts with the application icon.
#
# Install latest release from GitHub:
#   irm https://raw.githubusercontent.com/ArizalMuluk/kromabay/main/install.ps1 | iex
#
# Or build and install from a local clone (requires Rust/Cargo):
#   .\install.ps1 -FromSource
# ==============================================================================

param(
    [string]$Repo = $(if ($env:KROMABAY_REPO) { $env:KROMABAY_REPO } else { "ArizalMuluk/kromabay" }),
    [string]$Version = $(if ($env:KROMABAY_VERSION) { $env:KROMABAY_VERSION } else { "latest" }),
    [switch]$FromSource,
    [switch]$NoDesktopShortcut
)

$ErrorActionPreference = "Stop"

$InstallDir = Join-Path $env:LOCALAPPDATA "Kromabay"
$ExePath = Join-Path $InstallDir "kromabay.exe"
$IconPath = Join-Path $InstallDir "kromabay.ico"

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null

if ($FromSource) {
    if (-not (Test-Path "Cargo.toml")) {
        throw "-FromSource must be run from the root of the Kromabay repository."
    }
    Write-Host "==> Building Kromabay (release) from source..." -ForegroundColor Cyan
    cargo build --release
    Copy-Item "target\release\kromabay.exe" $ExePath -Force
    Copy-Item "assets\icons\kromabay.ico" $IconPath -Force
} else {
    $Asset = "kromabay-windows-x86_64.zip"
    if ($Version -eq "latest") {
        $Url = "https://github.com/$Repo/releases/latest/download/$Asset"
    } else {
        $Url = "https://github.com/$Repo/releases/download/$Version/$Asset"
    }

    $TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("kromabay-install-" + [System.Guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Force -Path $TmpDir | Out-Null

    try {
        $ZipPath = Join-Path $TmpDir $Asset
        Write-Host "==> Downloading Kromabay from $Url ..." -ForegroundColor Cyan
        Invoke-WebRequest -Uri $Url -OutFile $ZipPath -UseBasicParsing
        Expand-Archive -Path $ZipPath -DestinationPath $TmpDir -Force

        Copy-Item (Join-Path $TmpDir "kromabay.exe") $ExePath -Force
        if (Test-Path (Join-Path $TmpDir "kromabay.ico")) {
            Copy-Item (Join-Path $TmpDir "kromabay.ico") $IconPath -Force
        }
    } finally {
        Remove-Item -Recurse -Force $TmpDir -ErrorAction SilentlyContinue
    }
}

# Add install directory to User PATH if missing
$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
$PathEntries = @()
if ($UserPath) {
    $PathEntries = $UserPath.Split(";") | Where-Object { $_ -ne "" }
}
if ($PathEntries -notcontains $InstallDir) {
    $NewPath = ($PathEntries + $InstallDir) -join ";"
    [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
    Write-Host "==> Added $InstallDir to User PATH." -ForegroundColor Green
}

function New-AppShortcut {
    param([string]$ShortcutPath)
    $WshShell = New-Object -ComObject WScript.Shell
    $Shortcut = $WshShell.CreateShortcut($ShortcutPath)
    $Shortcut.TargetPath = $ExePath
    $Shortcut.WorkingDirectory = $InstallDir
    $Shortcut.Description = "Kromabay - Color Grading Studio"
    if (Test-Path $IconPath) {
        $Shortcut.IconLocation = "$IconPath,0"
    } else {
        $Shortcut.IconLocation = "$ExePath,0"
    }
    $Shortcut.Save()
}

$StartMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
New-AppShortcut -ShortcutPath (Join-Path $StartMenuDir "Kromabay.lnk")

if (-not $NoDesktopShortcut) {
    $DesktopDir = [Environment]::GetFolderPath("Desktop")
    New-AppShortcut -ShortcutPath (Join-Path $DesktopDir "Kromabay.lnk")
}

Write-Host ""
Write-Host "Kromabay installed successfully." -ForegroundColor Green
Write-Host "  Binary   : $ExePath"
Write-Host "  StartMenu: $(Join-Path $StartMenuDir 'Kromabay.lnk')"
if (-not $NoDesktopShortcut) {
    Write-Host "  Desktop  : $(Join-Path ([Environment]::GetFolderPath('Desktop')) 'Kromabay.lnk')"
}
Write-Host ""
Write-Host "Launch Kromabay from the Start Menu, Desktop shortcut, or by running 'kromabay'."
