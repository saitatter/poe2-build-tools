@echo off
rem Opens the app. A word opens its page: poe2-tools.bat expedition. For a start without a console: python -m poe2.app.shortcut
cd /d "%~dp0"
rem the Python of the launcher when it has 3.13, else the first one on the PATH
pyw -3.13 -c "" 2>nul && (start "" pyw -3.13 -m poe2.app %*) || (start "" pythonw -m poe2.app %*)
