; The installer of k0 for Windows (Inno Setup 6), for the person alone: no administrator is asked.
;   iscc /DVersion=1.3.0 scripts\windows\k0.iss      -> dist\k0-1.3.0-windows-setup.exe
; Uninstalling leaves the person's stories and settings (%USERPROFILE%\.k0, %LOCALAPPDATA%\k0-desk).
#ifndef Version
  #error Say the version: /DVersion=x.y.z
#endif

[Setup]
AppId={{6D0B7C1E-3B0C-4C52-9C39-0B5D6C1F4A10}
AppName=k0
AppVersion={#Version}
AppPublisher=ISH Consulting
AppPublisherURL=https://k0-board.com
DefaultDirName={localappdata}\Programs\k0
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputDir=..\..\dist
OutputBaseFilename=k0-{#Version}-windows-setup
SetupIconFile=..\..\assets\icon.ico
UninstallDisplayIcon={app}\k0-desk.exe
UninstallDisplayName=k0
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
; A k0 that is open is closed first, or its program could not be replaced.
CloseApplications=force
RestartApplications=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "it"; MessagesFile: "compiler:Languages\Italian.isl"

[Files]
Source: "..\..\target\release\k0-desk.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\k0"; Filename: "{app}\k0-desk.exe"
Name: "{userdesktop}\k0"; Filename: "{app}\k0-desk.exe"

[Run]
Filename: "{app}\k0-desk.exe"; Description: "{cm:LaunchProgram,k0}"; Flags: nowait postinstall skipifsilent
