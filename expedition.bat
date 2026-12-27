@echo off
rem Mark what matters on the Expedition map: uses the picture you just copied, or asks for a screenshot.
pushd "%~dp0"
python -m poe2.items.expedition --window %*
if errorlevel 1 pause
popd
