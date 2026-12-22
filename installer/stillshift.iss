; Build with pinned Inno Setup 6.4.3. The application remains a single native exe.
#ifndef AppExe
  #define AppExe "..\target\x86_64-pc-windows-msvc\release\stillshift.exe"
#endif
[Setup]
AppId={{03C38EC2-450D-4AA2-9CEE-5D138A760CB0}
AppName=Stillshift
AppVersion=1.0.0
AppVerName=Stillshift 1.0.0
AppPublisher=Stillshift contributors
AppPublisherURL=https://github.com/kenneweg/multi-monitor-wallpaper-manager
AppSupportURL=https://github.com/kenneweg/multi-monitor-wallpaper-manager/issues
DefaultDirName={localappdata}\Programs\Stillshift
DisableDirPage=yes
DefaultGroupName=Stillshift
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.22000
WizardStyle=modern
SetupIconFile=..\assets\icons\main.ico
UninstallDisplayIcon={app}\stillshift.exe
OutputDir=..\dist
OutputBaseFilename=stillshift-1.0.0-setup
Compression=lzma2/ultra64
SolidCompression=yes
CloseApplications=no
RestartApplications=no
SetupMutex=Local\Stillshift.Setup.v1
UsePreviousTasks=yes

[Tasks]
Name: startup; Description: "Start Stillshift when I sign in to Windows"; Flags: checkedonce

[Files]
Source: "{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Stillshift"; Filename: "{app}\stillshift.exe"; WorkingDir: "{app}"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Stillshift"; ValueData: """{app}\stillshift.exe"""; Tasks: startup; Flags: uninsdeletevalue

[Run]
Filename: "{app}\stillshift.exe"; Description: "Launch Stillshift"; Flags: nowait postinstall skipifsilent

[Code]
var
  WasRunning: Boolean;

function CloseStillshift: Boolean;
var
  Window: HWND;
  Attempt: Integer;
begin
  Result := True;
  if not CheckForMutexes('Local\Stillshift.Instance.v1') then exit;
  Window := FindWindowByClassName('Stillshift.EventWindow.v1');
  if Window <> 0 then PostMessage(Window, $0010, 0, 0);
  for Attempt := 1 to 200 do begin
    if not CheckForMutexes('Local\Stillshift.Instance.v1') then exit;
    Sleep(50);
  end;
  Result := False;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  WasRunning := CheckForMutexes('Local\Stillshift.Instance.v1');
  if not CloseStillshift then
    Result := 'Stillshift could not close cleanly. Exit it from the tray and retry.'
  else
    Result := '';
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  ResultCode: Integer;
begin
  if CurStep = ssPostInstall then begin
    { One Run value also takes over the existing manual install in this location. }
    if not WizardIsTaskSelected('startup') then
      RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Stillshift');
    { Interactive installs offer Launch; a silent upgrade restarts a running copy. }
    if WizardSilent and WasRunning then
      if not Exec(ExpandConstant('{app}\stillshift.exe'), '', ExpandConstant('{app}'), SW_SHOWNORMAL, ewNoWait, ResultCode) then
        RaiseException('Stillshift was installed but could not restart.');
  end;
end;

function InitializeUninstall: Boolean;
begin
  Result := CloseStillshift;
  if not Result then
    SuppressibleMsgBox('Stillshift could not close cleanly. Exit it from the tray and retry uninstall.', mbError, MB_OK, IDOK);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then begin
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Stillshift');
    { Silent uninstall always retains preferences. Never delete a wallpaper folder. }
    if not UninstallSilent then
      if MsgBox('Remove your Stillshift settings too? Your wallpaper images will be kept.', mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then begin
        DeleteFile(ExpandConstant('{localappdata}\Stillshift\settings.conf'));
        DeleteFile(ExpandConstant('{localappdata}\Stillshift\settings.tmp'));
        RemoveDir(ExpandConstant('{localappdata}\Stillshift'));
      end;
  end;
end;
