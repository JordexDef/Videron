; Videron desktop. Build with build-installer.ps1 from a verified Windows ZIP.
#ifndef TestSuffix
#define TestSuffix ""
#define RestartExe "Videron-Map.exe"
#else
#define RestartExe "probe.exe"
#endif
#define Edition "JordexDef.Videron.Rust" + TestSuffix
#define Protocol "videron" + TestSuffix
#define Client "Videron-Map.exe"

[Setup]
AppId={#Edition}
AppName=Videron{#TestSuffix}
AppVersion={#ReleaseVersion}
VersionInfoVersion={#NumericVersion}
VersionInfoProductVersion={#NumericVersion}
VersionInfoProductTextVersion={#ReleaseVersion}
AppPublisher=JordexDef
AppPublisherURL=https://github.com/JordexDef/Videron
AppSupportURL=https://github.com/JordexDef/Videron/issues
AppUpdatesURL=https://github.com/JordexDef/Videron/releases
PrivilegesRequired=lowest
MinVersion=10.0
#if Arch == "arm64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#else
SetupArchitecture=x64
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#endif
DefaultDirName={localappdata}\Programs\Videron{#TestSuffix}
DisableDirPage=no
DisableProgramGroupPage=yes
AllowNoIcons=yes
DisableReadyPage=yes
UninstallDisplayIcon={app}\{#Client}
SetupIconFile=..\assets\windows\videron.ico
WizardStyle=modern dynamic
OutputBaseFilename=Videron-Setup-{#Arch}
Compression=lzma2/fast
SolidCompression=yes
CloseApplications=no
RestartApplications=no
SetupMutex=Local\{#Edition}.Setup
ChangesAssociations=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"

[CustomMessages]
english.WrongFolder=Choose the existing Videron installation folder or an empty folder.
russian.WrongFolder=Выберите папку установленного Videron или пустую папку.
english.WaitFailed=Close Videron and try again. Your notes have not been changed.
russian.WaitFailed=Закройте Videron и повторите попытку. Ваши заметки сохранены в прежнем виде.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Payload}\{#Client}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\WebView2Loader.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\inter-LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\excalifont-LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\videron-installed.txt"; DestDir: "{app}"; Flags: ignoreversion

#if TestSuffix != ""
Source: "{#Payload}\probe.exe"; DestDir: "{app}"; Flags: ignoreversion
#endif

[Icons]
Name: "{autoprograms}\Videron{#TestSuffix}"; Filename: "{app}\{#Client}"; Check: not WizardNoIcons
Name: "{autodesktop}\Videron{#TestSuffix}"; Filename: "{app}\{#Client}"; Tasks: desktopicon

[Registry]
; Do not use uninsdeletekey. Another application might take ownership later.
Root: HKCU; Subkey: "Software\Classes\{#Protocol}"; ValueType: string; ValueName: ""; ValueData: "URL:Videron"; Check: RegisterLinks
Root: HKCU; Subkey: "Software\Classes\{#Protocol}"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""; Check: RegisterLinks
Root: HKCU; Subkey: "Software\Classes\{#Protocol}\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#Client}"" --open-note-uri ""%1"""; Check: RegisterLinks

[Run]
Filename: "{app}\{#Client}"; Description: "{cm:LaunchProgram,Videron}"; Flags: nowait postinstall skipifsilent

[Code]
const
  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#Edition}_is1';
  SchemeKey = 'Software\Classes\{#Protocol}';
  CommandKey = SchemeKey + '\shell\open\command';
  Synchronize = $00100000;
  ErrorInvalidParameter = 87;

var
  CanRegister: Boolean;

function OpenProcess(Access: Cardinal; Inherit: Boolean; PID: Cardinal): THandle;
  external 'OpenProcess@kernel32.dll stdcall';
function WaitForSingleObject(Process: THandle; Milliseconds: Cardinal): Cardinal;
  external 'WaitForSingleObject@kernel32.dll stdcall';
function CloseHandle(Handle: THandle): Boolean;
  external 'CloseHandle@kernel32.dll stdcall';

function WaitForClient(Value: String): Boolean;
var
  PID: Integer;
  Process: THandle;
begin
  Result := False;
  PID := StrToIntDef(Value, 0);
  if PID <= 0 then Exit;
  Process := OpenProcess(Synchronize, False, PID);
  if Process = 0 then begin
    // The client may have exited before Windows started Setup.
    Result := DLLGetLastError = ErrorInvalidParameter;
    Exit;
  end;
  try
    Result := WaitForSingleObject(Process, 120000) = 0;
  finally
    CloseHandle(Process);
  end;
end;

function OwnsLinks: Boolean;
var
  Command: String;
begin
  Result := RegQueryStringValue(HKCU, CommandKey, '', Command) and
    (CompareText(Command, ExpandConstant('"{app}\{#Client}" --open-note-uri "%1"')) = 0);
end;

function RegisterLinks: Boolean;
begin
  Result := CanRegister;
end;

function RestartRequested: Boolean;
begin
  Result := WizardSilent and (ExpandConstant('{param:RESTARTVIDERON|0}') = '1');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  OldDir, Dest, PID: String;
  Updating: Boolean;
begin
  Result := '';
  Dest := ExpandConstant('{app}');
  PID := ExpandConstant('{param:WAITPID|}');
  Updating := (PID <> '') or RestartRequested;
  // A marker can switch the profile, even if the portable executable was removed.
  if FileExists(AddBackslash(Dest) + 'videron-portable.txt') or
     DirExists(AddBackslash(Dest) + 'Videron-Data') then begin
    Result := CustomMessage('WrongFolder');
    Exit;
  end;
  if Updating or FileExists(AddBackslash(Dest) + '{#Client}') then begin
    if not RegQueryStringValue(HKCU, UninstallKey, 'InstallLocation', OldDir) or
       (CompareText(AddBackslash(OldDir), AddBackslash(Dest)) <> 0) or
       not FileExists(AddBackslash(Dest) + 'videron-installed.txt') then begin
      Result := CustomMessage('WrongFolder');
      Exit;
    end;
  end;
  if (PID <> '') and not WaitForClient(PID) then begin
    Result := CustomMessage('WaitFailed');
    Exit;
  end;
  CanRegister := not RegKeyExists(HKCR, '{#Protocol}') or OwnsLinks;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  ExitCode: Integer;
begin
  if (CurStep = ssDone) and RestartRequested then
    if not Exec(ExpandConstant('{app}\{#RestartExe}'), '', ExpandConstant('{app}'),
                SW_SHOWNORMAL, ewNoWait, ExitCode) then
      Log('Videron was updated but could not be restarted.');
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Value: String;
begin
  if (CurUninstallStep = usPostUninstall) and OwnsLinks then begin
    RegDeleteValue(HKCU, CommandKey, '');
    RegDeleteKeyIfEmpty(HKCU, CommandKey);
    RegDeleteKeyIfEmpty(HKCU, SchemeKey + '\shell\open');
    RegDeleteKeyIfEmpty(HKCU, SchemeKey + '\shell');
    if RegQueryStringValue(HKCU, SchemeKey, '', Value) and (Value = 'URL:Videron') then
      RegDeleteValue(HKCU, SchemeKey, '');
    if RegQueryStringValue(HKCU, SchemeKey, 'URL Protocol', Value) and (Value = '') then
      RegDeleteValue(HKCU, SchemeKey, 'URL Protocol');
    RegDeleteKeyIfEmpty(HKCU, SchemeKey);
  end;
end;
