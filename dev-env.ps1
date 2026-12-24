# Dot-source this to get cargo on PATH for the current shell only:  . .\dev-env.ps1
$t = Join-Path $PSScriptRoot '.toolchain'
$env:RUSTUP_HOME = "$t\rustup"
$env:CARGO_HOME = "$t\cargo"
$env:PATH = "$t\rustup\toolchains\stable-x86_64-pc-windows-msvc\bin;$env:PATH"
