@echo off
rem Opens the desktop app. A word opens its page: ExileKit.bat expedition.
cd /d "%~dp0"
if exist "target\release\exilekit-app.exe" (
    start "" "target\release\exilekit-app.exe" %*
    exit /b 0
)
if exist "target\debug\exilekit-app.exe" (
    start "" "target\debug\exilekit-app.exe" %*
    exit /b 0
)
cargo build --release --bin exilekit-app && start "" "target\release\exilekit-app.exe" %*
