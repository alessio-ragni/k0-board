; The installer of k0 for Windows (Inno Setup 6), for the person alone: no administrator is asked.
;   iscc /DVersion=1.3.0 scripts\windows\k0.iss      -> dist\k0-1.3.0-windows-setup.exe
; k0 updates itself with it: `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /UPDATE` waits for the k0 that
; started it to be gone, and starts k0 again whether the new one could be put in place or not.
; For the trial (installer.ps1): /DExe= another program than the one just built, /DBroken installs nothing.
; Uninstalling leaves the person's stories and settings (%USERPROFILE%\.k0, %LOCALAPPDATA%\k0-desk).
#ifndef Version
  #error Say the version: /DVersion=x.y.z
#endif
#ifndef Exe
  #define Exe "..\..\target\release\k0-desk.exe"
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
Source: "{#Exe}"; DestDir: "{app}"; DestName: "k0-desk.exe"; Flags: ignoreversion
Source: "..\..\target\release\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\k0"; Filename: "{app}\k0-desk.exe"
Name: "{userdesktop}\k0"; Filename: "{app}\k0-desk.exe"

[Run]
Filename: "{app}\k0-desk.exe"; Description: "{cm:LaunchProgram,k0}"; Flags: nowait postinstall skipifsilent

[Code]
function Updating: Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/UPDATE') = 0 then
      Result := True;
end;

var
  Installed: String;

{ Where k0 is: where it was installed, once Setup knows it; before that, where it goes by itself. }
function Program_: String;
begin
  Result := Installed;
  if Result = '' then
    Result := ExpandConstant('{localappdata}\Programs\k0\k0-desk.exe');
end;

{ A program that is running cannot be opened to be written. }
function InUse: Boolean;
var
  F: TFileStream;
begin
  Result := False;
  if not FileExists(Program_) then
    Exit;
  try
    F := TFileStream.Create(Program_, fmOpenReadWrite or fmShareExclusive);
    F.Free;
  except
    Result := True;
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Tries: Integer;
begin
  Result := '';
  if not Updating then
    Exit;
  Installed := ExpandConstant('{app}\k0-desk.exe');
  { Thirty seconds; one still open after that is closed as CloseApplications says. }
  Tries := 0;
  while InUse and (Tries < 150) do
  begin
    Sleep(200);
    Tries := Tries + 1;
  end;
#ifdef Broken
  Result := 'It installs nothing, for the trial.';
#endif
end;

{ The last thing done, installed or not: nobody is left without k0. }
procedure DeinitializeSetup;
var
  Code: Integer;
begin
  if Updating then
    Exec(Program_, '--restore-tabs', '', SW_SHOWNORMAL, ewNoWait, Code);
end;
