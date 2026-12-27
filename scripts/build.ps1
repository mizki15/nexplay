$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot/.."
if (Test-Path .tools/cargo/bin/cargo.exe) {
    $env:CARGO_HOME = "$PWD/.tools/cargo"
    $env:RUSTUP_HOME = "$PWD/.tools/rustup"
    $env:Path = "$PWD/.tools/cargo/bin;$PWD/.tools;$env:Path"
}
cargo build --locked --release
if ($LASTEXITCODE) { throw "Native build failed" }
cargo build --locked --release --lib --target wasm32-unknown-unknown
if ($LASTEXITCODE) { throw "Wasm build failed" }
wasm-bindgen --target web --out-dir web/pkg target/wasm32-unknown-unknown/release/nexplay.wasm
if ($LASTEXITCODE) { throw "Web binding failed" }
if (Get-Command dotnet -ErrorAction SilentlyContinue) {
    if (dotnet --list-sdks | Select-String '^10\.') {
        & "$PSScriptRoot/build-launcher.ps1"
    } else { Write-Warning 'Install .NET 10 SDK to build the Windows launcher.' }
} else { Write-Warning 'Install .NET 10 SDK to build the Windows launcher.' }
