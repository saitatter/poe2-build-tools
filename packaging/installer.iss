; Usage: iscc /DVersion=1.2.3 packaging\installer.iss      after PyInstaller. Installs for the user alone, so no administrator is needed.
#ifndef Version
  #define Version "0.0.0"
#endif

[Setup]
AppId=com.saitatter.poe2-build-tools
AppName=PoE2 Tools
AppVersion={#Version}
AppPublisher=saitatter
AppPublisherURL=https://github.com/saitatter/poe2-build-tools
DefaultDirName={localappdata}\Programs\PoE2 Tools
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\PoE2 Tools.exe
SetupIconFile=..\poe2\app\icon.ico
LicenseFile=..\LICENSE
SourceDir=.
OutputDir=..\dist
OutputBaseFilename=poe2-tools-windows-x64-installer
Compression=lzma2
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
WizardStyle=modern

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"

[InstallDelete]
; files of an older version must not be loaded beside the new ones
Type: filesandordirs; Name: "{app}\_internal"

[Files]
Source: "..\dist\PoE2 Tools\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\PoE2 Tools"; Filename: "{app}\PoE2 Tools.exe"
Name: "{autodesktop}\PoE2 Tools"; Filename: "{app}\PoE2 Tools.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\PoE2 Tools.exe"; Description: "{cm:LaunchProgram,PoE2 Tools}"; Flags: nowait postinstall skipifsilent
