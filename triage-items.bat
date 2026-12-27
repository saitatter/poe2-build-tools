@echo off
pushd "%~dp0"
python -m poe2.items.triage %*
popd
echo.
echo Report: %~dp0data\triage_report.md
pause
