@echo off
rem Opens the desktop app. A word opens its page: poe2-tools.bat expedition.
cd /d "%~dp0"
if exist "target\release\poe2-app.exe" (
    start "" "target\release\poe2-app.exe" %*
    exit /b 0
)
if exist "target\debug\poe2-app.exe" (
    start "" "target\debug\poe2-app.exe" %*
    exit /b 0
)
cargo build --release --bin poe2-app && start "" "target\release\poe2-app.exe" %*
