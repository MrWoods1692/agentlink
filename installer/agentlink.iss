; AgentLink CLI — Windows graphical installer (Inno Setup 6)
; Build in CI:
;   ISCC.exe /DAppVersion=<version> /DSourceExe=<path-to-agentlink.exe> installer\agentlink.iss
;
; Design notes:
; - Installs into the per-user Programs folder by default so the running CLI can self-update
;   silently (including background auto-update) without UAC every time.
; - Still requests admin once during setup/upgrade so it can terminate old daemons, migrate
;   configurations from the legacy "C:\Program Files\AgentLink" location and clean PATH entries.
; - Always kills running AgentLink processes before copying files: replacing a running exe was the
;   root cause of "reinstall succeeded but the old version kept running".

#define MyAppName "AgentLink CLI"
#define MyAppPublisher "AgentLink"
#define MyAppURL "https://agentlink.mrcwoods.com"

#ifndef AppVersion
#define AppVersion "1.0.6"
#endif
#ifndef SourceExe
  #define SourceExe "..\target\x86_64-pc-windows-msvc\release\agentlink.exe"
#endif

[Setup]
AppId={{906D1740-279D-48D4-9DEA-0501C1FBA10C}
AppName={#MyAppName}
AppVersion={#AppVersion}
AppVerName={#MyAppName} {#AppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
AppUpdatesURL={#MyAppURL}/#/download
; User-writable install directory: future updates and auto-update need no administrator rights.
DefaultDirName={localappdata}\Programs\AgentLink
UsePreviousAppDir=no
DefaultGroupName={#MyAppName}
UninstallDisplayIcon={app}\agentlink.exe
LicenseFile=..\LICENSE
OutputDir=dist
OutputBaseFilename=AgentLink-Setup-{#AppVersion}-x64
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesInstallIn64BitMode=x64
ChangesEnvironment=yes
CloseApplications=yes
RestartApplications=no
PrivilegesRequired=admin

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "chinese"; MessagesFile: "ChineseSimplified.isl"

[Tasks]
Name: "addtopath"; Description: "将 AgentLink 加入当前用户 PATH（推荐，重启终端后生效）"; GroupDescription: "安装选项:"
Name: "desktopicon"; Description: "创建桌面快捷方式（打开本地管理面板）"; GroupDescription: "安装选项:"

[InstallDelete]
Type: files; Name: "{app}\agentlink.exe"
Type: files; Name: "{app}\agentlink.old.exe"
Type: files; Name: "{app}\setup.log"

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "agentlink.exe"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE"; Flags: ignoreversion

[Icons]
Name: "{group}\AgentLink 本地面板"; Filename: "{app}\agentlink.exe"; Parameters: "panel --open"; IconFilename: "{app}\agentlink.exe"
Name: "{group}\卸载 AgentLink CLI"; Filename: "{uninstallexe}"
Name: "{autodesktop}\AgentLink CLI"; Filename: "{app}\agentlink.exe"; Parameters: "panel --open"; IconFilename: "{app}\agentlink.exe"; Tasks: desktopicon

[Run]
; Device Key binding is handled by the custom wizard page below, not by a postinstall task.

[Code]
const
  EnvironmentKey = 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment';
  UserEnvironmentKey = 'Environment';
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';

var
  KeyPage: TInputQueryWizardPage;

procedure InitializeWizard;
begin
  KeyPage := CreateInputQueryPage(wpSelectTasks,
    '设备配置 · Device Key',
    '在安装窗口中完成设备绑定',
    '请先登录官网控制台生成 Device Key（格式 al_live_...）。' + #13#10 +
    'Key 为必填项，安装器会在安装完成后验证 Key 并绑定此设备。');
  KeyPage.Add('控制面服务器地址:', False);
  KeyPage.Add('Device Key:', False);
  KeyPage.Values[0] := ExpandConstant('{param:SERVER|https://agentlink.mrcwoods.com}');
  // Silent/unattended installs can pass /KEY=al_live_... and /SERVER=https://...
  KeyPage.Values[1] := ExpandConstant('{param:KEY|}');
end;

function NextButtonClick(CurPageID: Integer): Boolean;
var
  S, K: string;
begin
  Result := True;
  if CurPageID = KeyPage.ID then
  begin
    S := Trim(KeyPage.Values[0]);
    K := Trim(KeyPage.Values[1]);
    if (S = '') or (Pos('http://', Lowercase(S)) <> 1) and (Pos('https://', Lowercase(S)) <> 1) then
    begin
      if not WizardSilent then
        MsgBox('请输入有效的控制面服务器地址（http:// 或 https:// 开头）。', mbError, MB_OK);
      Result := False;
      Exit;
    end;
    if (K = '') or (Pos('al_live_', K) <> 1) then
    begin
      if not WizardSilent then
        MsgBox('请填写有效的 Device Key（以 al_live_ 开头）。可在官网控制台「设备与 Key」中生成。', mbError, MB_OK);
      Result := False;
    end;
  end;
end;

function TrimTrailingSlash(S: string): string;
begin
  Result := S;
  while (Length(Result) > 3) and (Result[Length(Result)] = '\') do
    Delete(Result, Length(Result), 1);
end;

function SamePath(A, B: string): Boolean;
begin
  Result := CompareText(TrimTrailingSlash(A), TrimTrailingSlash(B)) = 0;
end;

{ Kill every running AgentLink process (old daemon, old CLI, leftovers) so files can be replaced. }
procedure StopOldProcesses;
var
  ResultCode: Integer;
  I: Integer;
begin
  for I := 1 to 3 do
  begin
    Exec('taskkill.exe', '/F /IM agentlink.exe /T', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    Exec('taskkill.exe', '/F /IM agentlink.old.exe /T', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    Sleep(350);
  end;
end;

procedure RemovePathEntry(RootKey: Integer; const SubKey, ValueName, Path: string);
var
  Paths, Entry, NewPaths: string;
  P: Integer;
  Changed: Boolean;
begin
  if not RegQueryStringValue(RootKey, SubKey, ValueName, Paths) then
    Exit;
  NewPaths := '';
  Changed := False;
  P := Pos(';', Paths);
  while P > 0 do
  begin
    Entry := Trim(Copy(Paths, 1, P - 1));
    Paths := Copy(Paths, P + 1, MaxInt);
    if Entry <> '' then
    begin
      if SamePath(Entry, Path) then
        Changed := True
      else
        NewPaths := NewPaths + ';' + Entry;
    end;
    P := Pos(';', Paths);
  end;
  Entry := Trim(Paths);
  if Entry <> '' then
  begin
    if SamePath(Entry, Path) then
      Changed := True
    else
      NewPaths := NewPaths + ';' + Entry;
  end;
  if Length(NewPaths) > 0 then
    Delete(NewPaths, 1, 1);
  if Changed then
    RegWriteExpandStringValue(RootKey, SubKey, ValueName, NewPaths);
end;

{ Prepend Path to the user PATH, removing duplicates. }
procedure PrependUserPathEntry(Path: string);
var
  Paths, Entry, NewPaths: string;
  P: Integer;
begin
  if not RegQueryStringValue(HKCU, UserEnvironmentKey, 'Path', Paths) then
    Paths := '';
  NewPaths := Path;
  P := Pos(';', Paths);
  while P > 0 do
  begin
    Entry := Trim(Copy(Paths, 1, P - 1));
    Paths := Copy(Paths, P + 1, MaxInt);
    if (Entry <> '') and (not SamePath(Entry, Path)) then
      NewPaths := NewPaths + ';' + Entry;
    P := Pos(';', Paths);
  end;
  Entry := Trim(Paths);
  if (Entry <> '') and (not SamePath(Entry, Path)) then
    NewPaths := NewPaths + ';' + Entry;
  RegWriteExpandStringValue(HKCU, UserEnvironmentKey, 'Path', NewPaths);
end;

procedure CleanupLegacyInstallation(OldDir, NewDir: string);
begin
  // Remove stale AgentLink entries from both Machine and User PATH so the old program files copy
  // can never shadow the newly installed binary again.
  RemovePathEntry(HKLM, EnvironmentKey, 'Path', OldDir);
  RemovePathEntry(HKCU, UserEnvironmentKey, 'Path', OldDir);
  RemovePathEntry(HKLM, EnvironmentKey, 'Path', NewDir);
  RemovePathEntry(HKCU, UserEnvironmentKey, 'Path', NewDir);
  if not SamePath(OldDir, NewDir) then
  begin
    if DirExists(OldDir) then
      DelTree(OldDir, True, True, True);
  end;
  // Autostart entry is re-created by `agentlink setup` using the new executable path.
  RegDeleteValue(HKCU, RunKey, 'AgentLink');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  OldDir, NewDir: string;
begin
  Result := '';
  StopOldProcesses;
  NewDir := ExpandConstant('{app}');
  OldDir := ExpandConstant('{autopf}\AgentLink');
  CleanupLegacyInstallation(OldDir, NewDir);
end;

procedure RunDeviceSetup;
var
  S, K, Exe, Params, Cmd, LogFile: string;
  ResultCode: Integer;
begin
  S := Trim(KeyPage.Values[0]);
  K := Trim(KeyPage.Values[1]);
  Exe := ExpandConstant('{app}\agentlink.exe');
  LogFile := ExpandConstant('{app}\setup.log');
  Params := 'setup --server "' + S + '" --key "' + K + '" --yes --relay false';
  Cmd := '/c ""' + Exe + '" ' + Params + ' > "' + LogFile + '" 2>&1"';
  if Exec(ExpandConstant('{cmd}'), Cmd, '', SW_HIDE, ewWaitUntilTerminated, ResultCode) and (ResultCode = 0) then
  begin
    if not WizardSilent then
      MsgBox('安装完成，Device Key 已验证，设备绑定成功。' + #13#10 +
        '现在即可用 agentlink devices / agentlink exec 操作同账号允许的机器；' + #13#10 +
        '打开 AgentLink 本地面板（桌面快捷方式）会自动启动后台守护进程。', mbInformation, MB_OK);
  end
  else
  begin
    if not WizardSilent then
      MsgBox('安装完成，但设备绑定失败。' + #13#10 + '请查看日志: ' + LogFile + #13#10 + '确认 Key 有效且网络可达后，运行 agentlink setup 重试。', mbError, MB_OK);
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('addtopath') then
    PrependUserPathEntry(ExpandConstant('{app}'));
  if CurStep = ssDone then
    RunDeviceSetup;
end;

function InitializeUninstall(): Boolean;
begin
  StopOldProcesses;
  Result := True;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
  begin
    RemovePathEntry(HKCU, UserEnvironmentKey, 'Path', ExpandConstant('{app}'));
    RemovePathEntry(HKLM, EnvironmentKey, 'Path', ExpandConstant('{app}'));
  end;
end;
