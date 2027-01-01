; Usage: iscc /DVersion=1.2.3 packaging\installer.iss      after staging dist\ExileKit. Installs for the user alone, so no administrator is needed.
#ifndef Version
  #define Version "0.0.0"
#endif

[Setup]
AppId=com.saitatter.poe2-tools
AppName=ExileKit
AppVersion={#Version}
AppPublisher=saitatter
AppPublisherURL=https://github.com/saitatter/poe2-tools
DefaultDirName={localappdata}\Programs\ExileKit
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\ExileKit.exe
SetupIconFile=exilekit.ico
LicenseFile=..\LICENSE
SourceDir=.
OutputDir=..\dist
OutputBaseFilename=exilekit-windows-x64-installer
Compression=lzma2
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
WizardStyle=modern

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"

[InstallDelete]
; Keep the original AppId for upgrades and retire the previous launcher and shortcuts.
Type: files; Name: "{app}\PoE2 Tools.exe"
Type: files; Name: "{autoprograms}\PoE2 Tools.lnk"
Type: files; Name: "{autodesktop}\PoE2 Tools.lnk"
; files of an older version must not be loaded beside the new ones
Type: filesandordirs; Name: "{app}\_internal"

[Files]
Source: "..\dist\ExileKit\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\ExileKit"; Filename: "{app}\ExileKit.exe"
Name: "{autodesktop}\ExileKit"; Filename: "{app}\ExileKit.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\ExileKit.exe"; Description: "{cm:LaunchProgram,ExileKit}"; Flags: nowait postinstall skipifsilent
; The app started this installer to update itself, and opens again.
Filename: "{app}\ExileKit.exe"; Flags: nowait; Check: Updated

[Code]
function Updated: Boolean;
begin
  Result := ExpandConstant('{param:UPDATED|0}') = '1';
end;
