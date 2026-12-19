; AgentLink CLI — Windows graphical installer (Inno Setup 6)
; Build in CI:
;   ISCC.exe /DAppVersion=<version> /DSourceExe=<path-to-agentlink.exe> installer\agentlink.iss

#define MyAppName "AgentLink CLI"
#define MyAppPublisher "AgentLink"
#define MyAppURL "https://agentlink.mrcwoods.com"

#ifndef AppVersion
  #define AppVersion "1.0.2"
#endif
#ifndef SourceExe
  #define SourceExe "..\target\x86_64-pc-windows-msvc\release\agentlink.exe"
#endif

[Setup]
AppId={{906D1740-279D-48D4-9DEA-0501C1FBA10C}}
AppName={#MyAppName}
AppVersion={#AppVersion}
AppVerName={#MyAppName} {#AppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
AppUpdatesURL={#MyAppURL}/#/download
DefaultDirName={autopf}\AgentLink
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
PrivilegesRequired=admin

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "chinese"; MessagesFile: "ChineseSimplified.isl"

[Tasks]
Name: "addtopath"; Description: "将 AgentLink 加入系统 PATH（推荐，重启终端后生效）"; GroupDescription: "安装选项:"
Name: "desktopicon"; Description: "创建桌面快捷方式（打开本地管理面板）"; GroupDescription: "安装选项:"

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

var
  KeyPage: TInputQueryWizardPage;

procedure InitializeWizard;
begin
  KeyPage := CreateInputQueryPage(wpSelectTasks,
    '设备配置 · Device Key',
    '在安装窗口中完成设备绑定',
    '请先登录官网控制台生成 Device Key（格式 al_live_...），填入下方后安装器会自动完成绑定。' + #13#10 +
    '留空则跳过绑定，安装后仍可运行 agentlink setup 手动配置。');
  KeyPage.Add('控制面服务器地址:', False);
  KeyPage.Add('Device Key:', False);
  KeyPage.Values[0] := 'https://agentlink.mrcwoods.com';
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
      MsgBox('请输入有效的控制面服务器地址（http:// 或 https:// 开头）。', mbError, MB_OK);
      Result := False;
      Exit;
    end;
    if (K <> '') and (Pos('al_live_', K) <> 1) then
    begin
      MsgBox('Device Key 格式不正确，应以 al_live_ 开头。', mbError, MB_OK);
      Result := False;
    end;
  end;
end;

procedure EnvAddPath(Path: string);
var
  Paths: string;
begin
  if RegQueryStringValue(HKEY_LOCAL_MACHINE, EnvironmentKey, 'Path', Paths) then
  begin
    if Pos(';' + Uppercase(Path) + ';', ';' + Uppercase(Paths) + ';') = 0 then
      RegWriteStringValue(HKEY_LOCAL_MACHINE, EnvironmentKey, 'Path', Paths + ';' + Path);
  end;
end;

procedure EnvRemovePath(Path: string);
var
  Paths, Entry, NewPaths: string;
  PosSep: Integer;
begin
  if not RegQueryStringValue(HKEY_LOCAL_MACHINE, EnvironmentKey, 'Path', Paths) then
    Exit;
  NewPaths := '';
  PosSep := Pos(';', Paths);
  while PosSep > 0 do
  begin
    Entry := Copy(Paths, 1, PosSep - 1);
    Paths := Copy(Paths, PosSep + 1, MaxInt);
    if (Entry <> '') and (CompareText(Entry, Path) <> 0) then
      NewPaths := NewPaths + ';' + Entry;
    PosSep := Pos(';', Paths);
  end;
  if (Paths <> '') and (CompareText(Paths, Path) <> 0) then
    NewPaths := NewPaths + ';' + Paths;
  if Length(NewPaths) > 0 then
    Delete(NewPaths, 1, 1);
  RegWriteStringValue(HKEY_LOCAL_MACHINE, EnvironmentKey, 'Path', NewPaths);
end;

procedure RunDeviceSetup;
var
  S, K, Exe, Params, Cmd, LogFile: string;
  ResultCode: Integer;
begin
  S := Trim(KeyPage.Values[0]);
  K := Trim(KeyPage.Values[1]);
  if K = '' then
  begin
    MsgBox('安装完成。未填写 Device Key，已跳过设备绑定。' + #13#10 + '稍后可运行 agentlink setup 完成配置。', mbInformation, MB_OK);
    Exit;
  end;
  Exe := ExpandConstant('{app}\agentlink.exe');
  LogFile := ExpandConstant('{app}\setup.log');
  Params := 'setup --server "' + S + '" --key "' + K + '" --yes --relay false';
  Cmd := '/c ""' + Exe + '" ' + Params + ' > "' + LogFile + '" 2>&1"';
  if Exec(ExpandConstant('{cmd}'), Cmd, '', SW_HIDE, ewWaitUntilTerminated, ResultCode) and (ResultCode = 0) then
    MsgBox('安装完成，Device Key 已配置，设备绑定成功。' + #13#10 + '运行 agentlink status 查看状态。', mbInformation, MB_OK)
  else
    MsgBox('安装完成，但设备绑定失败。' + #13#10 + '请查看日志: ' + LogFile + #13#10 + '确认 Key 有效且网络可达后，运行 agentlink setup 重试。', mbError, MB_OK);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('addtopath') then
    EnvAddPath(ExpandConstant('{app}'));
  if CurStep = ssDone then
    RunDeviceSetup;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    EnvRemovePath(ExpandConstant('{app}'));
end;
