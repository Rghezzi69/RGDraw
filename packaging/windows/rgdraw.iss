; Inno Setup script for the RGDraw Windows installer.
; Build it with build-installer.ps1 (which passes the version), or:
;   ISCC.exe /DAppVersion=1.0.0 packaging\windows\rgdraw.iss
; Paths are relative to this file.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{8F3C2A51-6B7D-4E1A-9C2F-5D0B7A3E1F42}
AppName=RGDraw
AppVersion={#AppVersion}
AppVerName=RGDraw {#AppVersion}
AppPublisher=the RGDraw authors
AppPublisherURL=https://github.com/Rghezzi69/RGDraw
AppSupportURL=https://github.com/Rghezzi69/RGDraw/issues
AppComments=Drawing program modelled on Micrografx Windows Draw 3.0
DefaultDirName={autopf}\RGDraw
DefaultGroupName=RGDraw
DisableProgramGroupPage=yes
; Installs for the current user without admin rights; the first page offers
; "install for all users" (needs admin).
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\..\dist
OutputBaseFilename=RGDraw-{#AppVersion}-setup
SetupIconFile=..\icons\rgdraw.ico
UninstallDisplayIcon={app}\rgdraw.exe
UninstallDisplayName=RGDraw
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ChangesAssociations=yes

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "openwith"; Description: "Add RGDraw to the ""Open with"" menu for SVG files (doesn't change your default SVG app)"; GroupDescription: "File types:"

[Files]
Source: "..\..\target\release\rgdraw.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\samples\*.svg"; DestDir: "{app}\samples"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE-MIT"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\RGDraw"; Filename: "{app}\rgdraw.exe"; Comment: "Draw and edit SVG drawings"
Name: "{autodesktop}\RGDraw"; Filename: "{app}\rgdraw.exe"; Tasks: desktopicon

[Registry]
; A ProgID for SVG drawings, listed under "Open with". The default app for .svg
; is left alone.
Root: HKA; Subkey: "Software\Classes\rgdraw.svg"; ValueType: string; ValueName: ""; ValueData: "SVG drawing"; Flags: uninsdeletekey; Tasks: openwith
Root: HKA; Subkey: "Software\Classes\rgdraw.svg\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\rgdraw.exe,0"; Tasks: openwith
Root: HKA; Subkey: "Software\Classes\rgdraw.svg\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\rgdraw.exe"" ""%1"""; Tasks: openwith
Root: HKA; Subkey: "Software\Classes\.svg\OpenWithProgids"; ValueType: string; ValueName: "rgdraw.svg"; ValueData: ""; Flags: uninsdeletevalue; Tasks: openwith
Root: HKA; Subkey: "Software\Classes\Applications\rgdraw.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "RGDraw"; Flags: uninsdeletekey; Tasks: openwith
Root: HKA; Subkey: "Software\Classes\Applications\rgdraw.exe\SupportedTypes"; ValueType: string; ValueName: ".svg"; ValueData: ""; Tasks: openwith
Root: HKA; Subkey: "Software\Classes\Applications\rgdraw.exe\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\rgdraw.exe"" ""%1"""; Tasks: openwith

[Run]
Filename: "{app}\rgdraw.exe"; Description: "{cm:LaunchProgram,RGDraw}"; Flags: nowait postinstall skipifsilent
