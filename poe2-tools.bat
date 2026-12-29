@echo off
rem Opens the app. A word opens its page: poe2-tools.bat expedition. For a start without a console: python -m poe2.app.shortcut
cd /d "%~dp0"
start "" pythonw -m poe2.app %*
