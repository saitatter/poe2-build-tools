@echo off
python "%~dp0scripts\triage.py" %*
echo.
echo Report: %~dp0data\triage_report.md
pause
