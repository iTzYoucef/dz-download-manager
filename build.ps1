# Builds Dz Download Manager and puts everything it needs in dist\DzDM.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
cargo build --release
if ($LASTEXITCODE) { exit $LASTEXITCODE }
$out = Join-Path $PSScriptRoot 'dist\DzDM'
New-Item -ItemType Directory -Force "$out\extension" | Out-Null
Copy-Item target\release\dzdm.exe, target\release\dzdm-host.exe $out -Force
Copy-Item extension\* "$out\extension" -Recurse -Force
$loader = Get-ChildItem target\release\build -Recurse -Filter WebView2Loader.dll | Where-Object { $_.Directory.Name -eq 'x64' } | Select-Object -First 1
Copy-Item $loader.FullName $out -Force
Write-Host "Ready: $out"
