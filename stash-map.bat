@echo off
rem Shows the last scanned stash tab with a price on every item.
pushd "%~dp0"
python -m poe2.items.stash_map %*
if errorlevel 1 pause
popd
