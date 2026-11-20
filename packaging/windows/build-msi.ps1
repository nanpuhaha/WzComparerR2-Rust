# PowerShell script to compile WzDumper MSI using WiX Toolset
param(
    [string]$SourceDir = "dist",
    [string]$OutDir = "dist",
    [string]$Arch = "x86_64"
)

$ErrorActionPreference = "Stop"

$MsiName = "wz-gui-windows-${Arch}.msi"
$MsiPath = Join-Path $OutDir $MsiName
$WxsPath = Join-Path $PSScriptRoot "wz-gui.wxs"

Write-Host "Building MSI installer: $MsiPath from source in $SourceDir"

if (Get-Command candle.exe -ErrorAction SilentlyContinue) {
    Write-Host "WiX v3 detected (candle/light)..."
    $WixObj = Join-Path $OutDir "wz-gui.wixobj"
    & candle.exe -dSourceDir="$SourceDir" -out "$WixObj" "$WxsPath"
    & light.exe -out "$MsiPath" "$WixObj"
    Remove-Item -Force "$WixObj" -ErrorAction SilentlyContinue
    Write-Host "Successfully generated MSI: $MsiPath"
} elseif (Get-Command wix.exe -ErrorAction SilentlyContinue) {
    Write-Host "WiX v4 detected (wix build)..."
    & wix.exe build -d "SourceDir=$SourceDir" -o "$MsiPath" "$WxsPath"
    Write-Host "Successfully generated MSI: $MsiPath"
} else {
    Write-Warning "WiX Toolset (candle.exe or wix.exe) not found. Packaging as portable ZIP fallback."
    $ZipPath = Join-Path $OutDir "wz-gui-windows-${Arch}.zip"
    Compress-Archive -Path (Join-Path $SourceDir "*") -DestinationPath $ZipPath -Force
    Write-Host "Created portable ZIP: $ZipPath"
}
