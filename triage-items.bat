@echo off
pushd "%~dp0"
if exist "target\release\exilekit-cli.exe" (
    "target\release\exilekit-cli.exe" triage %*
) else if exist "target\debug\exilekit-cli.exe" (
    "target\debug\exilekit-cli.exe" triage %*
) else (
    cargo run --release --bin exilekit-cli -- triage %*
)
popd
echo.
echo Report: %~dp0data\triage_report.md
pause
