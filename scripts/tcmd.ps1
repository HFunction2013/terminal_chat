# Cross-platform development dispatcher (PowerShell wrapper around `tcmd`).
$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root
cargo run --quiet -p tcmd -- @args
exit $LASTEXITCODE