@echo off
python "%~dp0scripts\triage.py" %*
echo.
echo Raport: %~dp0data\triage_report.md
pause
