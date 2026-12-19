; AgentLink CLI — Windows graphical installer (Inno Setup 6)
; Build in CI:
;   ISCC.exe /DAppVersion=<version> /DSourceExe=<path-to-agentlink.exe> installer\agentlink.iss

#define MyAppName "AgentLink CLI"
#define MyAppPublisher "AgentLink"
#define MyAppURL "https://agentlink.mrcwoods.com"

#ifndef AppVersion
  #define AppVersion "1.0.1"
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
Name: "runsetup"; Description: "安装完成后运行初始化向导"; GroupDescription: "安装选项:"; Flags: unchecked

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "agentlink.exe"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE"; Flags: ignoreversion

[Icons]
Name: "{group}\AgentLink 本地面板"; Filename: "{app}\agentlink.exe"; Parameters: "panel --open"; IconFilename: "{app}\agentlink.exe"
Name: "{group}\卸载 AgentLink CLI"; Filename: "{uninstallexe}"
Name: "{autodesktop}\AgentLink CLI"; Filename: "{app}\agentlink.exe"; Parameters: "panel --open"; IconFilename: "{app}\agentlink.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\agentlink.exe"; Parameters: "setup"; Description: "运行初始化向导，绑定 Device Key"; Flags: nowait postinstall skipifsilent; Tasks: runsetup

[Code]
const
  EnvironmentKey = 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment';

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

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('addtopath') then
    EnvAddPath(ExpandConstant('{app}'));
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    EnvRemovePath(ExpandConstant('{app}'));
end;
