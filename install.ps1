# ==============================================================================
# Lumagrade Windows Installer (PowerShell)
# Installs `lumagrade.exe`, adds it to User PATH, and creates Start Menu and
# Desktop shortcuts with the application icon.
#
# Install latest release from GitHub:
#   irm https://raw.githubusercontent.com/ArizalMuluk/lumagrade/main/install.ps1 | iex
#
# Or build and install from a local clone (requires Rust/Cargo):
#   .\install.ps1 -FromSource
# ==============================================================================

param(
    [string]$Repo = $(if ($env:LUMAGRADE_REPO) { $env:LUMAGRADE_REPO } else { "ArizalMuluk/lumagrade" }),
    [string]$Version = $(if ($env:LUMAGRADE_VERSION) { $env:LUMAGRADE_VERSION } else { "latest" }),
    [switch]$FromSource,
    [switch]$NoDesktopShortcut
)

$ErrorActionPreference = "Stop"

$InstallDir = Join-Path $env:LOCALAPPDATA "Lumagrade"
$ExePath = Join-Path $InstallDir "lumagrade.exe"
$IconPath = Join-Path $InstallDir "lumagrade.ico"

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null

if ($FromSource) {
    if (-not (Test-Path "Cargo.toml")) {
        throw "-FromSource must be run from the root of the Lumagrade repository."
    }
    Write-Host "==> Building Lumagrade (release) from source..." -ForegroundColor Cyan
    cargo build --release
    Copy-Item "target\release\lumagrade.exe" $ExePath -Force
    Copy-Item "assets\icons\lumagrade.ico" $IconPath -Force
} else {
    $Asset = "lumagrade-windows-x86_64.zip"
    if ($Version -eq "latest") {
        $Url = "https://github.com/$Repo/releases/latest/download/$Asset"
    } else {
        $Url = "https://github.com/$Repo/releases/download/$Version/$Asset"
    }

    $TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("lumagrade-install-" + [System.Guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Force -Path $TmpDir | Out-Null

    try {
        $ZipPath = Join-Path $TmpDir $Asset
        Write-Host "==> Downloading Lumagrade from $Url ..." -ForegroundColor Cyan
        Invoke-WebRequest -Uri $Url -OutFile $ZipPath -UseBasicParsing
        Expand-Archive -Path $ZipPath -DestinationPath $TmpDir -Force

        Copy-Item (Join-Path $TmpDir "lumagrade.exe") $ExePath -Force
        if (Test-Path (Join-Path $TmpDir "lumagrade.ico")) {
            Copy-Item (Join-Path $TmpDir "lumagrade.ico") $IconPath -Force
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
    $Shortcut.Description = "Lumagrade - Color Grading Studio"
    if (Test-Path $IconPath) {
        $Shortcut.IconLocation = "$IconPath,0"
    } else {
        $Shortcut.IconLocation = "$ExePath,0"
    }
    $Shortcut.Save()
}

$StartMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
New-AppShortcut -ShortcutPath (Join-Path $StartMenuDir "Lumagrade.lnk")

if (-not $NoDesktopShortcut) {
    $DesktopDir = [Environment]::GetFolderPath("Desktop")
    New-AppShortcut -ShortcutPath (Join-Path $DesktopDir "Lumagrade.lnk")
}

Write-Host ""
Write-Host "Lumagrade installed successfully." -ForegroundColor Green
Write-Host "  Binary   : $ExePath"
Write-Host "  StartMenu: $(Join-Path $StartMenuDir 'Lumagrade.lnk')"
if (-not $NoDesktopShortcut) {
    Write-Host "  Desktop  : $(Join-Path ([Environment]::GetFolderPath('Desktop')) 'Lumagrade.lnk')"
}
Write-Host ""
Write-Host "Launch Lumagrade from the Start Menu, Desktop shortcut, or by running 'lumagrade'."
