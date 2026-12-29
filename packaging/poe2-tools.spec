"""PyInstaller: dist/PoE2 Tools with the window and poe2-cli.exe, which share their files.
Usage: pyinstaller --noconfirm packaging/poe2-tools.spec"""
import os

from PyInstaller.utils.hooks import collect_submodules

ROOT = os.path.dirname(SPECPATH)
ICON = os.path.join(ROOT, "poe2", "app", "icon.ico")

# what the modules read from their own folders; estimates_worker.py runs in a Python of its own
datas = [(os.path.join(ROOT, name), ".") for name in ("config.example.json", "LICENSE", "pyproject.toml")]
for folder, _, names in os.walk(os.path.join(ROOT, "poe2")):
    datas += [(os.path.join(folder, name), os.path.relpath(folder, ROOT)) for name in names
              if name.endswith((".lua", ".json", ".js", ".ico")) or name == "estimates_worker.py"]
datas.append((os.path.join(ROOT, ".claude", "skills"), "skills"))

a = Analysis(
    [os.path.join(ROOT, "packaging", "entry.py")],
    pathex=[ROOT],
    datas=datas,
    hiddenimports=[name for name in collect_submodules("poe2") if not name.endswith("estimates_worker")],
    excludes=["tkinter", "matplotlib", "pytest", "PySide6"],
)
# the developer tools of the browser that only shows the login page: 85 MB
a.datas = [entry for entry in a.datas if "qtwebengine_devtools_resources" not in entry[0]]
pyz = PYZ(a.pure)
window = EXE(pyz, a.scripts, [], exclude_binaries=True, name="PoE2 Tools", icon=ICON, console=False, upx=False)
cli = EXE(pyz, a.scripts, [], exclude_binaries=True, name="poe2-cli", icon=ICON, console=True, upx=False)
COLLECT(window, cli, a.binaries, a.datas, upx=False, name="PoE2 Tools")
