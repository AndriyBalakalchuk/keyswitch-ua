#ifndef MyAppVersion
  #error MyAppVersion is required
#endif
#ifndef SourceDir
  #error SourceDir is required
#endif
#ifndef OutputDir
  #error OutputDir is required
#endif
#ifndef SetupIcon
  #error SetupIcon is required
#endif
#ifndef Arch
  #define Arch "x64"
#endif
#if Arch == "arm64"
  #define ArchitecturesSupported "arm64"
  #define ArchitecturesIn64BitMode "arm64"
#elif Arch == "x64"
  #define ArchitecturesSupported "x64compatible"
  #define ArchitecturesIn64BitMode "x64compatible"
#elif Arch == "x86"
  #define ArchitecturesSupported "x86compatible"
  #define ArchitecturesIn64BitMode ""
#else
  #error Arch must be x64, arm64 or x86
#endif

[Setup]
AppId={{A7C92B4F-5D1E-48A3-9C26-1E8B4F0A3D72}
AppName=KeySwitch UA
AppVersion={#MyAppVersion}
AppPublisher=Andriy Balakalchuk
AppPublisherURL=https://github.com/AndriyBalakalchuk/keyswitch-ua
AppSupportURL=https://github.com/AndriyBalakalchuk/keyswitch-ua/issues
AppUpdatesURL=https://github.com/AndriyBalakalchuk/keyswitch-ua/releases
DefaultDirName={localappdata}\Programs\KeySwitchUA
DefaultGroupName=KeySwitch UA
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir={#OutputDir}
OutputBaseFilename=KeySwitch-Setup-{#MyAppVersion}-{#Arch}
SetupIconFile={#SetupIcon}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed={#ArchitecturesSupported}
ArchitecturesInstallIn64BitMode={#ArchitecturesIn64BitMode}
UninstallDisplayIcon={app}\resources\keyswitch.ico
VersionInfoVersion={#MyAppVersion}.0
VersionInfoCompany=Andriy Balakalchuk
VersionInfoDescription=KeySwitch UA installer
VersionInfoProductName=KeySwitch UA
VersionInfoProductVersion={#MyAppVersion}

[Languages]
Name: "ukrainian"; MessagesFile: "compiler:Languages\Ukrainian.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Створити ярлик на робочому столі"; GroupDescription: "Додаткові ярлики:"; Flags: unchecked

[Files]
Source: "{#SourceDir}\KeySwitch.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\resources\*"; DestDir: "{app}\resources"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\KeySwitch UA"; Filename: "{app}\KeySwitch.exe"; IconFilename: "{app}\resources\keyswitch.ico"
Name: "{autodesktop}\KeySwitch UA"; Filename: "{app}\KeySwitch.exe"; IconFilename: "{app}\resources\keyswitch.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\KeySwitch.exe"; Description: "Запустити KeySwitch UA"; Flags: nowait postinstall skipifsilent
Filename: "{app}\KeySwitch.exe"; Parameters: "--hidden"; Flags: nowait skipifnotsilent; Check: IsKeySwitchAutoUpdate

[Code]
const
  // The single-instance mutex of the running application (constants::MUTEX_NAME of ks-win).
  KeySwitchMutex = 'Local\io.github.andriybalakalchuk.KeySwitchUA';
  UpdateExitGraceMilliseconds = 10000;
  ForcedExitWaitMilliseconds = 5000;
  FileReleaseMilliseconds = 500;
  ExeReleaseTries = 40;
  ExeReleasePollMilliseconds = 250;
  PollMilliseconds = 100;

function IsKeySwitchAutoUpdate: Boolean;
begin
  Result := CompareText(
    ExpandConstant('{param:KEYSWITCHUPDATE|0}'),
    '1') = 0;
end;

function WaitForKeySwitchToExit(Milliseconds: Integer): Boolean;
var
  Waited: Integer;
begin
  Waited := 0;
  while CheckForMutexes(KeySwitchMutex) and (Waited < Milliseconds) do
  begin
    Sleep(PollMilliseconds);
    Waited := Waited + PollMilliseconds;
  end;
  Result := not CheckForMutexes(KeySwitchMutex);
end;

procedure StopKeySwitch(GraceMilliseconds: Integer);
var
  ResultCode: Integer;
begin
  if not CheckForMutexes(KeySwitchMutex) then
    Exit;
  if not WaitForKeySwitchToExit(GraceMilliseconds) then
  begin
    Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM KeySwitch.exe', '', SW_HIDE,
      ewWaitUntilTerminated, ResultCode);
    WaitForKeySwitchToExit(ForcedExitWaitMilliseconds);
  end;
  Sleep(FileReleaseMilliseconds);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  if IsKeySwitchAutoUpdate then
    StopKeySwitch(UpdateExitGraceMilliseconds)
  else
    StopKeySwitch(0);
  Result := '';
end;

procedure DeleteKeySwitchExe;
var
  Exe: String;
  Tries: Integer;
begin
  Exe := ExpandConstant('{app}\KeySwitch.exe');
  Tries := 0;
  while FileExists(Exe) and not DeleteFile(Exe) and (Tries < ExeReleaseTries) do
  begin
    Log('KeySwitch.exe is still in use, waiting for it');
    Sleep(ExeReleasePollMilliseconds);
    Tries := Tries + 1;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    StopKeySwitch(0);
    DeleteKeySwitchExe;
    RegDeleteValue(
      HKEY_CURRENT_USER,
      'Software\Microsoft\Windows\CurrentVersion\Run',
      'KeySwitch');
  end;
end;
