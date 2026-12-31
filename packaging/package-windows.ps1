# Builds the download for Windows and puts it in the folder `dist`. Run it on Windows.
$ErrorActionPreference = "Stop"
$PSNativeCommandUseErrorActionPreference = $true
Set-Location "$PSScriptRoot/.."
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"').Matches[0].Groups[1].Value
$name = "voxel-$version-windows-x86_64"
$target = "x86_64-pc-windows-msvc"
# Otherwise the game would need a library that many computers don't have.
$env:RUSTFLAGS = "-C target-feature=+crt-static"
$env:PYTHONUTF8 = "1"
cargo build --release --locked --target $target
New-Item -ItemType Directory "dist/$name" | Out-Null
Copy-Item "target/$target/release/voxel.exe" "dist/$name/"
Copy-Item LICENSE "dist/$name/LICENSE.txt"
Copy-Item packaging/READ-ME-FIRST-windows.txt "dist/$name/READ-ME-FIRST.txt"
python packaging/licences.py $target | Out-File -Encoding utf8 "dist/$name/THIRD-PARTY-LICENCES.txt"
Compress-Archive "dist/$name" "dist/$name.zip"
Write-Output "dist/$name.zip"
