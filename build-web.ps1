# Builds the website into dist\web. Needs, once:
#   rustup target add wasm32-unknown-unknown
#   cargo install wasm-bindgen-cli --version 0.2.130 --locked     (the version in Cargo.lock)
#   a clang that can produce WebAssembly, for SQLite: the one in the Android NDK is found by
#   itself, any other can be named in $env:WASM_CLANG_DIR (the folder with clang and llvm-ar)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$bin = $env:WASM_CLANG_DIR
if (-not $bin) { $bin = Get-ChildItem "$env:LOCALAPPDATA\Android\Sdk\ndk\*\toolchains\llvm\prebuilt\windows-x86_64\bin\clang.exe" -ErrorAction SilentlyContinue | Select-Object -Last 1 -ExpandProperty DirectoryName }
if (-not $bin) { throw 'No clang found. Install the Android NDK or set WASM_CLANG_DIR.' }
$env:CC_wasm32_unknown_unknown = "$bin\clang.exe"
$env:AR_wasm32_unknown_unknown = "$bin\llvm-ar.exe"
# Error messages name source files. Keep this computer's folders, and so the user's name, out of them.
# The stack is larger than usual for deeply nested documents.
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$cargo=cargo", "--remap-path-prefix=$PSScriptRoot=hexaview", '-Clink-arg=-zstack-size=16777216' -join [char]0x1f
cargo build --profile web --target wasm32-unknown-unknown --bin hexaview --target-dir target/web
if ($LASTEXITCODE -ne 0) { throw 'The build failed' }

$out = 'dist\web'
New-Item -ItemType Directory -Force $out | Out-Null
wasm-bindgen --target web --no-typescript --remove-name-section --out-dir $out target\web\wasm32-unknown-unknown\web\hexaview.wasm
if ($LASTEXITCODE -ne 0) { throw 'wasm-bindgen failed' }
Copy-Item web\index.html, web\page.css, web\page.js, web\icon.png $out -Force
Get-ChildItem $out -File | Format-Table Name, Length
