param([string]$Out = "target/wave")
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot/.."
if (Test-Path .tools/cargo/bin/cargo.exe) {
    $env:CARGO_HOME = "$PWD/.tools/cargo"
    $env:RUSTUP_HOME = "$PWD/.tools/rustup"
    $env:Path = "$PWD/.tools/cargo/bin;$env:Path"
}
cargo build --release --locked --bin nexplay
if ($LASTEXITCODE) { throw "Host build failed" }
$src = New-Item -ItemType Directory -Force target/wave-source
Copy-Item examples/benchmark/project.json,examples/benchmark/scene.json -Destination $src
rustc --edition=2021 --crate-type=cdylib --target wasm32-unknown-unknown -C panic=abort -C opt-level=s -C link-arg=--max-memory=67108864 -C strip=symbols examples/benchmark/guest.rs -o "$src/game.wasm"
if ($LASTEXITCODE) { throw "Guest build failed" }
./target/release/nexplay.exe pack $src --out $Out
if ($LASTEXITCODE) { throw "Pack failed. Specify a new directory with -Out" }
./target/release/nexplay.exe validate "$Out/manifest.json"
if ($LASTEXITCODE) { throw "Validation failed" }
