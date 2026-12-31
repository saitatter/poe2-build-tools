@echo off
pushd "%~dp0"
if exist "rust\target\release\poe2-cli.exe" (
    "rust\target\release\poe2-cli.exe" triage %*
) else if exist "rust\target\debug\poe2-cli.exe" (
    "rust\target\debug\poe2-cli.exe" triage %*
) else (
    cargo run --release --manifest-path rust\Cargo.toml --bin poe2-cli -- triage %*
)
popd
echo.
echo Report: %~dp0data\triage_report.md
pause
