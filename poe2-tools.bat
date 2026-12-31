@echo off
rem Opens the Rust desktop app. A word opens its page: poe2-tools.bat expedition.
cd /d "%~dp0"
if exist "rust\target\release\poe2-app.exe" (
    start "" "rust\target\release\poe2-app.exe" %*
    exit /b 0
)
if exist "rust\target\debug\poe2-app.exe" (
    start "" "rust\target\debug\poe2-app.exe" %*
    exit /b 0
)
cargo build --release --manifest-path rust\Cargo.toml --bin poe2-app && start "" "rust\target\release\poe2-app.exe" %*
