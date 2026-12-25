# Makes both ways to share HexaView: an installer, and one file to copy anywhere (-x86: for 32-bit Windows).
# All Hexa apps do this in the same way: with release.ps1 in the folder that holds them, which writes to
# its Releases folder.
param([switch]$x86)
$all = Join-Path $PSScriptRoot '..\release.ps1'
if (-not (Test-Path $all)) { throw 'release.ps1 was not found in the folder above HexaView.' }
& $all HexaView -For $(if ($x86) { 'windows-x86' } else { 'windows-x64' })
exit $LASTEXITCODE
