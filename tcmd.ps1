# Cross-platform development dispatcher (PowerShell wrapper around `tcmd`).
$ErrorActionPreference = "Stop"
$Root = $PSScriptRoot
Set-Location $Root
cargo run --quiet -p tcmd -- @args
exit $LASTEXITCODE