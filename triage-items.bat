@echo off
pushd "%~dp0"
if exist "target\release\poe2-cli.exe" (
    "target\release\poe2-cli.exe" triage %*
) else if exist "target\debug\poe2-cli.exe" (
    "target\debug\poe2-cli.exe" triage %*
) else (
    cargo run --release --bin poe2-cli -- triage %*
)
popd
echo.
echo Report: %~dp0data\triage_report.md
pause
