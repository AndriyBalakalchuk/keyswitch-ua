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
; A new version unpacked for a trial leaves nothing outside its folder, and no uninstaller in it.
Uninstallable=not IsTrial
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

[CustomMessages]
ukrainian.UpdateFailed=KeySwitch UA не оновився до версії {#MyAppVersion}
english.UpdateFailed=KeySwitch UA was not updated to version {#MyAppVersion}
ukrainian.FilesHeld=Файли KeySwitch UA не можна замінити: їх тримає інша програма або на це немає прав.
english.FilesHeld=The files of KeySwitch UA cannot be replaced: another program holds them, or there is no right to.
ukrainian.PreviousNotKept=Не вдалося зберегти попередню версію на час оновлення: можливо, на диску немає місця.
english.PreviousNotKept=The previous version could not be kept for the time of the update: the disk may be full.
ukrainian.ProgramGone=Файл нової версії зник одразу після встановлення. Зазвичай його видаляє антивірус.
english.ProgramGone=The file of the new version disappeared right after it was installed. As a rule an antivirus removes it.
ukrainian.DoesNotRun=Нова версія не запрацювала на цьому комп’ютері.
english.DoesNotRun=The new version did not start working on this computer.
ukrainian.NotFinished=Встановлення перервалося.
english.NotFinished=The installation was broken off.
ukrainian.PreviousWorks=Попередню версію повернуто, вона працює.
english.PreviousWorks=The previous version is back and works.
ukrainian.PreviousLost=Повернути попередню версію не вдалося: KeySwitch UA зараз не працює.
english.PreviousLost=The previous version could not be brought back: KeySwitch UA is not running now.
ukrainian.WhatToDo=Дозвольте KeySwitch UA в антивірусі та встановіть нову версію зі сторінки випуску.
english.WhatToDo=Allow KeySwitch UA in your antivirus and install the new version from the release page.
ukrainian.OpenRelease=Відкрити сторінку випуску
english.OpenRelease=Open the release page
ukrainian.CloseMessage=Закрити
english.CloseMessage=Close

; The program goes last: an installation broken off before it leaves the old one, which finds the update again.
[Files]
Source: "{#SourceDir}\resources\*"; DestDir: "{app}\resources"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceDir}\KeySwitch.exe"; DestDir: "{app}"; Flags: ignoreversion

; Left by an update the computer went off in.
[UninstallDelete]
Type: filesandordirs; Name: "{app}\KeySwitch-update"

[Icons]
Name: "{group}\KeySwitch UA"; Filename: "{app}\KeySwitch.exe"; IconFilename: "{app}\resources\keyswitch.ico"; Check: not IsTrial
Name: "{autodesktop}\KeySwitch UA"; Filename: "{app}\KeySwitch.exe"; IconFilename: "{app}\resources\keyswitch.ico"; Tasks: desktopicon; Check: not IsTrial

[Run]
Filename: "{app}\KeySwitch.exe"; Description: "Запустити KeySwitch UA"; Flags: nowait postinstall skipifsilent

[Code]
const
  // The single-instance mutex of the running application (constants::MUTEX_NAME of ks-win).
  KeySwitchMutex = 'Local\io.github.andriybalakalchuk.KeySwitchUA';
  // What Windows shows among the installed programs (AppId).
  InstalledKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{A7C92B4F-5D1E-48A3-9C26-1E8B4F0A3D72}_is1';
  UpdateExitGraceMilliseconds = 10000;
  ForcedExitWaitMilliseconds = 5000;
  FileReleaseMilliseconds = 500;
  ExeReleaseTries = 40;
  ExeReleasePollMilliseconds = 250;
  PollMilliseconds = 100;
  // How long a silent update waits for a file another program holds.
  HeldFilesWaitMilliseconds = 30000;
  HeldFilesPollMilliseconds = 1000;
  // Beside the program: the previous version, until the new one works. The program tries a new version in this folder before
  // it starts the update (UPDATE_FOLDER_NAME of ks-updates).
  UpdateFolderName = 'KeySwitch-update';
  // How long the new program may take to start: an antivirus reads it first.
  StartWaitMilliseconds = 60000;
  // An antivirus that judges the new program late takes it away in this time.
  SettleMilliseconds = 5000;

var
  // The program a silent update stopped, until the new one works: brought back if it never does.
  StoppedExe: String;
  // Why it does not.
  Failure: String;
  // Whether that program and its resources are kept, and what Windows said of it.
  Kept: Boolean;
  KeptName, KeptVersion: String;

// The program tries a new version before it makes room for it: the files are only unpacked into the folder /DIR names, and the
// program that works is left alone (UNPACKING_ARGUMENTS of ks-updates).
function IsTrial: Boolean;
begin
  Result := CompareText(
    ExpandConstant('{param:KEYSWITCHTRIAL|0}'),
    '1') = 0;
end;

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

procedure KillKeySwitch;
var
  ResultCode: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM KeySwitch.exe', '', SW_HIDE,
    ewWaitUntilTerminated, ResultCode);
  WaitForKeySwitchToExit(ForcedExitWaitMilliseconds);
end;

procedure StopKeySwitch(GraceMilliseconds: Integer);
begin
  if not CheckForMutexes(KeySwitchMutex) then
    Exit;
  if not WaitForKeySwitchToExit(GraceMilliseconds) then
    KillKeySwitch;
  Sleep(FileReleaseMilliseconds);
end;

// Whether no other program holds a file of the folder: one held (by a backup, an antivirus) cannot be replaced.
function FilesAreFree(Folder, Mask: String): Boolean;
var
  Found: TFindRec;
  Stream: TFileStream;
begin
  Result := True;
  if not FindFirst(Folder + '\' + Mask, Found) then
    Exit;
  try
    repeat
      if (Found.Attributes and FILE_ATTRIBUTE_DIRECTORY) <> 0 then
      begin
        if (Found.Name <> '.') and (Found.Name <> '..') then
          Result := FilesAreFree(Folder + '\' + Found.Name, Mask);
      end
      else
        try
          Stream := TFileStream.Create(Folder + '\' + Found.Name, fmOpenReadWrite or fmShareExclusive);
          Stream.Free;
        except
          Log('In use: ' + Folder + '\' + Found.Name + ': ' + GetExceptionMessage);
          Result := False;
        end;
    until not Result or not FindNext(Found);
  finally
    FindClose(Found);
  end;
end;

// The files of [Files]; the others of the folder the person picked are not ours.
function KeySwitchFilesAreFree: Boolean;
begin
  Result := FilesAreFree(ExpandConstant('{app}'), 'KeySwitch.exe') and FilesAreFree(ExpandConstant('{app}\resources'), '*');
end;

// Nobody answers "try again" for a silent update: it waits for the files itself, before it touches any of them.
function WaitForFiles: Boolean;
var
  Waited: Integer;
begin
  Waited := 0;
  Result := KeySwitchFilesAreFree;
  while not Result and (Waited < HeldFilesWaitMilliseconds) do
  begin
    Sleep(HeldFilesPollMilliseconds);
    Waited := Waited + HeldFilesPollMilliseconds;
    Result := KeySwitchFilesAreFree;
  end;
end;

// Copies the files of a folder, and of the folders in it, over those of another.
function CopyFolder(Source, Target: String): Boolean;
var
  Found: TFindRec;
begin
  Result := ForceDirectories(Target);
  if not Result or not FindFirst(Source + '\*', Found) then
    Exit;
  try
    repeat
      if (Found.Attributes and FILE_ATTRIBUTE_DIRECTORY) = 0 then
        Result := FileCopy(Source + '\' + Found.Name, Target + '\' + Found.Name, False)
      else if (Found.Name <> '.') and (Found.Name <> '..') then
        Result := CopyFolder(Source + '\' + Found.Name, Target + '\' + Found.Name);
    until not Result or not FindNext(Found);
  finally
    FindClose(Found);
  end;
end;

// The folder of the program, with its last backslash, and the one beside it where the previous version is kept.
function ProgramFolder: String;
begin
  Result := ExtractFilePath(StoppedExe);
end;

function KeptFolder: String;
begin
  Result := ProgramFolder + UpdateFolderName;
end;

// Copied and not moved: the old program stays in its place until the new one takes it.
procedure KeepPrevious;
begin
  DelTree(KeptFolder, True, True, True);
  RegQueryStringValue(HKEY_CURRENT_USER, InstalledKey, 'DisplayName', KeptName);
  RegQueryStringValue(HKEY_CURRENT_USER, InstalledKey, 'DisplayVersion', KeptVersion);
  Kept := CopyFolder(ProgramFolder + 'resources', KeptFolder + '\resources') and FileCopy(StoppedExe, KeptFolder + '\KeySwitch.exe', False);
end;

// Nothing is kept where the update gave up before it replaced anything.
function BringPreviousBack: Boolean;
var
  Tries: Integer;
begin
  Result := not Kept;
  if Result then
    Exit;
  if KeptVersion <> '' then
  begin
    RegWriteStringValue(HKEY_CURRENT_USER, InstalledKey, 'DisplayName', KeptName);
    RegWriteStringValue(HKEY_CURRENT_USER, InstalledKey, 'DisplayVersion', KeptVersion);
  end;
  CopyFolder(KeptFolder + '\resources', ProgramFolder + 'resources');
  Tries := 0;
  repeat
    Result := FileCopy(KeptFolder + '\KeySwitch.exe', StoppedExe, False);
    if not Result then
      Sleep(ExeReleasePollMilliseconds);
    Tries := Tries + 1;
  until Result or (Tries >= ExeReleaseTries);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if IsKeySwitchAutoUpdate then
  begin
    StopKeySwitch(UpdateExitGraceMilliseconds);
    StoppedExe := ExpandConstant('{app}\KeySwitch.exe');
    if not WaitForFiles then
      Failure := CustomMessage('FilesHeld')
    // A copy that runs from the portable archive installs the program, and there may be none to keep.
    else if FileExists(StoppedExe) then
    begin
      KeepPrevious;
      if not Kept then
        Failure := CustomMessage('PreviousNotKept');
    end;
    Result := Failure;
  end
  else if not IsTrial then
    StopKeySwitch(0);
end;

// Whether a program started goes on running: it takes its mutex, and holds it, and its file is there a while later.
function StartsAndStays(Exe: String): Boolean;
var
  ResultCode, Waited: Integer;
begin
  Result := Exec(Exe, '--hidden', '', SW_SHOWNORMAL, ewNoWait, ResultCode);
  if not Result then
  begin
    if Failure = '' then
      Failure := SysErrorMessage(ResultCode);
    Exit;
  end;
  Waited := 0;
  while FileExists(Exe) and not CheckForMutexes(KeySwitchMutex) and (Waited < StartWaitMilliseconds) do
  begin
    Sleep(PollMilliseconds);
    Waited := Waited + PollMilliseconds;
  end;
  Sleep(SettleMilliseconds);
  Result := FileExists(Exe) and CheckForMutexes(KeySwitchMutex);
end;

// The end of an update: the new program works, or DeinitializeSetup brings the previous one back.
procedure StartUpdated;
begin
  if StartsAndStays(StoppedExe) then
  begin
    DelTree(KeptFolder, True, True, True);
    StoppedExe := '';
    Exit;
  end;
  if not FileExists(StoppedExe) then
    Failure := CustomMessage('ProgramGone')
  else if Failure = '' then
    Failure := CustomMessage('DoesNotRun');
  // One that hangs before it takes its mutex holds its file all the same.
  KillKeySwitch;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and (StoppedExe <> '') then
    StartUpdated;
end;

// The files are in their places by then, and Setup calls that a success: a failed update ends as "a fatal error occurred
// during the actual installation process" does.
function GetCustomSetupExitCode: Integer;
begin
  Result := 0;
  if Failure <> '' then
    Result := 4;
end;

// A silent update fails out of sight: the user is told what happened, what works now and what to do.
procedure TellOfFailure(PreviousWorks: Boolean);
var
  Works: String;
  ResultCode: Integer;
begin
  if PreviousWorks then
    Works := CustomMessage('PreviousWorks')
  else
    Works := CustomMessage('PreviousLost');
  if TaskDialogMsgBox(CustomMessage('UpdateFailed'), Failure + #13#10#13#10 + Works + #13#10#13#10 + CustomMessage('WhatToDo'), mbError,
    MB_OKCANCEL, [CustomMessage('OpenRelease'), CustomMessage('CloseMessage')], 0) = IDOK then
    ShellExec('open', 'https://github.com/AndriyBalakalchuk/keyswitch-ua/releases/tag/v{#MyAppVersion}', '', '', SW_SHOWNORMAL, ewNoWait, ResultCode);
end;

// An update that did not come to its end left the user without KeySwitch, with no word of it.
procedure DeinitializeSetup;
var
  Works: Boolean;
begin
  if StoppedExe = '' then
    Exit;
  if Failure = '' then
    Failure := CustomMessage('NotFinished');
  // One that is still quitting would take the new start for a second one; one that goes on needs none.
  Works := not WaitForKeySwitchToExit(UpdateExitGraceMilliseconds) or (BringPreviousBack and StartsAndStays(StoppedExe));
  if Works then
    DelTree(KeptFolder, True, True, True);
  TellOfFailure(Works);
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
