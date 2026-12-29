@echo off
rem Opens the app: stash prices, to do list, Expedition planner, sales and settings.
pushd "%~dp0"
python -c "import PyQt6, PIL, numpy" 2>nul || goto missing
rem pythonw has no console, so this window closes at once
start "" pythonw -m poe2.app %*
popd
exit /b
:missing
echo The window needs some packages. Install them once with:
echo   python -m pip install PyQt6 pillow numpy scipy
popd
pause
