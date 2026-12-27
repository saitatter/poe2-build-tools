@echo off
pushd "%~dp0"
python -m poe2.items.collect_items %*
popd
pause
