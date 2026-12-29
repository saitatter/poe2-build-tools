"""Puts a shortcut to the window on the desktop. Unlike a .bat file it opens no console.

Usage: python -m poe2.app.shortcut        (the installer of the package makes one itself)
"""
import base64, os, subprocess, sys

from poe2.app import missing_packages
from poe2.core import config, program

ICON = os.path.join(os.path.dirname(os.path.abspath(__file__)), "icon.ico")


def script(target, words, folder, icon):
    """PowerShell that makes the shortcut and prints where it is."""
    quoted = ["'%s'" % text.replace("'", "''") for text in (program.NAME + ".lnk", target, words, folder, icon)]
    return ("$ErrorActionPreference = 'Stop'; $ProgressPreference = 'SilentlyContinue'; $path = Join-Path ([Environment]::GetFolderPath('Desktop')) %s; $made = (New-Object -ComObject WScript.Shell).CreateShortcut($path); "
            "$made.TargetPath = %s; $made.Arguments = %s; $made.WorkingDirectory = %s; $made.IconLocation = %s; $made.Save(); $path") % tuple(quoted)


def main():
    missing = missing_packages()
    if missing:
        sys.exit(missing)
    target, *words = program.command("poe2.app", window=True)
    text = script(target, " ".join(words), config.ROOT, ICON)
    done = subprocess.run(["powershell", "-NoProfile", "-EncodedCommand", base64.b64encode(text.encode("utf-16-le")).decode("ascii")], stdout=subprocess.PIPE)
    if done.returncode:
        sys.exit("the shortcut could not be made")
    print("made " + done.stdout.decode("mbcs", "replace").strip())


if __name__ == "__main__":
    main()
