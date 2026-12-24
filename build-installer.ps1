# build-installer.ps1 — makes both ways to share HexaView, in the dist folder:
#   dist\HexaView-Setup.exe      the installer (Start menu, uninstaller)
#   dist\HexaView-portable.exe   one file: copy it anywhere and run it
# Run it from the HexaView folder:  .\build-installer.ps1

# Each step checks its own result ($LASTEXITCODE). We don't use $ErrorActionPreference = "Stop",
# because cargo prints its normal progress on the error stream, and Windows PowerShell would stop on it.
Set-Location $PSScriptRoot

Write-Host "1/3 Building the optimized program..."
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

Write-Host "2/3 Making the portable version..."
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target\release\hexaview.exe dist\HexaView-portable.exe -Force

Write-Host "3/3 Making the installer..."
# Inno Setup's compiler can be in one of these places.
$iscc = @(
  "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
  "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
  "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw "Inno Setup not found. Install it with: winget install JRSoftware.InnoSetup" }
& $iscc /Q installer.iss
if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed" }

Get-ChildItem dist | Format-Table Name, @{ n = "Size (MB)"; e = { [math]::Round($_.Length / 1MB, 1) } }
