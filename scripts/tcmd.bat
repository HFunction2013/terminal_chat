@echo off
rem Cross-platform development dispatcher (cmd.exe wrapper around `tcmd`).
setlocal
pushd "%~dp0.."
cargo run --quiet -p tcmd -- %*
set "CODE=%ERRORLEVEL%"
popd
exit /b %CODE%