; Inno Setup script for Tramitedoc Agent (release-rust.yml); same AppId as 1.x (tramitedoc-agent-py): 2.x installs over 1.x, cleans its firewall rule and AV exclusion, and 1.x can reinstall over it (rollback).
#define MyAppName "Tramitedoc Agent"
#define MyAppVersion "PLACEHOLDER_VERSION"
#define MyAppPublisher "Gobierno Regional de Ayacucho - OTIC"
#define MyAppURL "https://github.com/stella-rs/tramitedoc-agent"
#define MyAppExeName "tramitedoc-agent.exe"
#define MyIcon "icon.ico"
#define MyAppDir "C:\Tramitedoc"

[Setup]
AppId={{C782E51A-9B4D-4F23-9F93-7933927B5E14}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
AppUpdatesURL={#MyAppURL}
DefaultDirName={#MyAppDir}
DisableDirPage=yes
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
OutputDir=..\..\dist\release
OutputBaseFilename=tramitedoc-agent-setup-windows
SetupIconFile={#MyIcon}
Compression=lzma
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=admin
; Close it automatically if running
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "startup"; Description: "Iniciar con Windows"; GroupDescription: "Opciones de ejecucion:"

[Files]
Source: "..\..\dist\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
; Font: always update
Source: "..\..\configs\assets\LiberationSans-Regular.ttf"; DestDir: "{app}\assets"; Flags: ignoreversion
; Logos: install only if missing (keeps each entity's customizations)
Source: "..\..\configs\assets\logo.png"; DestDir: "{app}\assets"; Flags: onlyifdoesntexist
Source: "..\..\configs\assets\logo-vb.png"; DestDir: "{app}\assets"; Flags: onlyifdoesntexist

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyIcon}"
Name: "{commondesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon; IconFilename: "{app}\{#MyIcon}"

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[Registry]
; Cleanup: older installers wrote this HKCU Run key for the installing (admin) user, pinning the agent to that user's folders and cert store.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueName: "TramitedocAgent"; Flags: deletevalue

[Code]
const
  TaskName = 'TramitedocAgent';
  SEM_FAILCRITICALERRORS = $0001;
  SEM_NOGPFAULTERRORBOX = $0002;

function SetErrorMode(uMode: UINT): UINT;
  external 'SetErrorMode@kernel32.dll stdcall';

procedure RemoveAutoStartTask(); forward;

function InitializeSetup(): Boolean;
var
  ResultCode: Integer;
  ExePath: String;
  Attempts: Integer;
begin
  // SEM_NOGPFAULTERRORBOX hides the WER dialog when an AV/EDR-injected DLL crashes child processes (0xc0000142) without changing the install outcome.
  SetErrorMode(SEM_FAILCRITICALERRORS or SEM_NOGPFAULTERRORBOX);

  // Remove the scheduled task NOW so its triggers can't revive the agent mid-install; ssPostInstall recreates it.
  RemoveAutoStartTask();

  // taskkill doesn't guarantee the exe handle is released: retry kill+delete for up to ~10s ({app} isn't ready yet, so use the compile-time {#MyAppDir}); Inno's Retry/Skip is the last resort.
  ExePath := '{#MyAppDir}\{#MyAppExeName}';
  Attempts := 0;
  while FileExists(ExePath) and (not DeleteFile(ExePath)) and (Attempts < 20) do
  begin
    Exec('taskkill.exe', '/f /im ' + '{#MyAppExeName}', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    Sleep(500);
    Attempts := Attempts + 1;
  end;

  Result := True;
end;

function BuildTaskXML(ExePath: String): String;
begin
  // Scheduled task for ANY user (group S-1-5-32-545) on logon, Fast User Switching and unlock; Parallel lets other sessions start, the agent mutex and WS bind retries handle duplicates.
  Result :=
    '<?xml version="1.0" encoding="UTF-16"?>' + #13#10 +
    '<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">' + #13#10 +
    '  <Triggers>' + #13#10 +
    '    <LogonTrigger><Enabled>true</Enabled></LogonTrigger>' + #13#10 +
    '    <SessionStateChangeTrigger><Enabled>true</Enabled><StateChange>ConsoleConnect</StateChange></SessionStateChangeTrigger>' + #13#10 +
    '    <SessionStateChangeTrigger><Enabled>true</Enabled><StateChange>SessionUnlock</StateChange></SessionStateChangeTrigger>' + #13#10 +
    '  </Triggers>' + #13#10 +
    '  <Principals>' + #13#10 +
    '    <Principal id="Author"><GroupId>S-1-5-32-545</GroupId><RunLevel>LeastPrivilege</RunLevel></Principal>' + #13#10 +
    '  </Principals>' + #13#10 +
    '  <Settings>' + #13#10 +
    '    <MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy>' + #13#10 +
    '    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>' + #13#10 +
    '    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>' + #13#10 +
    '    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>' + #13#10 +
    '  </Settings>' + #13#10 +
    '  <Actions Context="Author">' + #13#10 +
    '    <Exec><Command>' + ExePath + '</Command></Exec>' + #13#10 +
    '  </Actions>' + #13#10 +
    '</Task>';
end;

procedure RegisterAutoStartTask();
var
  XmlPath: String;
  ResultCode: Integer;
begin
  XmlPath := ExpandConstant('{tmp}\tramitedoc-task.xml');
  SaveStringToFile(XmlPath, BuildTaskXML(ExpandConstant('{app}\{#MyAppExeName}')), False);
  Exec('schtasks.exe', '/Create /TN "' + TaskName + '" /XML "' + XmlPath + '" /F',
    '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

procedure RemoveAutoStartTask();
var
  ResultCode: Integer;
begin
  Exec('schtasks.exe', '/Delete /TN "' + TaskName + '" /F', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

// Controlled Folder Access protects Documents\TDOCUMENTOS: allow the agent, ONLYOFFICE and Word via the HKLM64 registry keys directly (powershell.exe fails to start on some EDR-protected machines).
const
  CfaAllowedAppsKey = 'SOFTWARE\Microsoft\Windows Defender\Windows Defender Exploit Guard\Controlled Folder Access\AllowedApplications';
  DefenderExclusionPathsKey = 'SOFTWARE\Microsoft\Windows Defender\Exclusions\Paths';

procedure AllowThroughCFAIfExists(ExePath: String);
begin
  if FileExists(ExePath) then
    RegWriteDWordValue(HKLM64, CfaAllowedAppsKey, ExePath, 0);
end;

// 1.x excluded {app} from AV (its single-file packed exe tripped heuristics); the native binary doesn't need it, so the exclusion is removed.
procedure RemoveDefenderExclusion();
begin
  RegDeleteValue(HKLM64, DefenderExclusionPathsKey, ExpandConstant('{app}'));
end;

procedure ApplyDefenderSettings();
begin
  // Agent
  RegWriteDWordValue(HKLM64, CfaAllowedAppsKey, ExpandConstant('{app}\{#MyAppExeName}'), 0);
  // ONLYOFFICE Desktop Editors: Click-to-Run/classic, 32 and 64 bit
  AllowThroughCFAIfExists('C:\Program Files\ONLYOFFICE\DesktopEditors\editors.exe');
  AllowThroughCFAIfExists('C:\Program Files\ONLYOFFICE\DesktopEditors\x2t.exe');
  AllowThroughCFAIfExists('C:\Program Files\ONLYOFFICE\DesktopEditors\converter\x2t.exe');
  AllowThroughCFAIfExists('C:\Program Files (x86)\ONLYOFFICE\DesktopEditors\editors.exe');
  AllowThroughCFAIfExists('C:\Program Files (x86)\ONLYOFFICE\DesktopEditors\x2t.exe');
  AllowThroughCFAIfExists('C:\Program Files (x86)\ONLYOFFICE\DesktopEditors\converter\x2t.exe');
  // Microsoft Word: Click-to-Run (M365 / Office 2019-2024) and classic MSI, Office 2013 (15) and later, 32 and 64 bit
  AllowThroughCFAIfExists('C:\Program Files\Microsoft Office\root\Office16\WINWORD.EXE');
  AllowThroughCFAIfExists('C:\Program Files (x86)\Microsoft Office\root\Office16\WINWORD.EXE');
  AllowThroughCFAIfExists('C:\Program Files\Microsoft Office\Office16\WINWORD.EXE');
  AllowThroughCFAIfExists('C:\Program Files (x86)\Microsoft Office\Office16\WINWORD.EXE');
  AllowThroughCFAIfExists('C:\Program Files\Microsoft Office\Office15\WINWORD.EXE');
  AllowThroughCFAIfExists('C:\Program Files (x86)\Microsoft Office\Office15\WINWORD.EXE');
  RemoveDefenderExclusion();
end;

procedure RemoveDefenderSettings();
begin
  RegDeleteValue(HKLM64, CfaAllowedAppsKey, ExpandConstant('{app}\{#MyAppExeName}'));
  RegDeleteValue(HKLM64, DefenderExclusionPathsKey, ExpandConstant('{app}'));
end;

// The agent listens only on 127.0.0.1 and the firewall doesn't filter loopback: delete the inbound rule 1.x created.
procedure RemoveFromFirewall();
var
  ResultCode: Integer;
  ExePath: String;
begin
  ExePath := ExpandConstant('{app}\{#MyAppExeName}');
  Exec('netsh.exe',
    'advfirewall firewall delete rule name="Tramitedoc Agent" program="' + ExePath + '"',
    '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

// Machine policy (policy.json, overrides each user's config.json): /ORIGINS="https://a,https://b" /APIS="https://api" /CONFIRM=0|1; without them an existing policy is kept.
function JsonString(S: String): String;
begin
  StringChangeEx(S, '\', '\\', True);
  StringChangeEx(S, '"', '\"', True);
  Result := '"' + S + '"';
end;

function JsonList(Csv: String): String;
var
  Item: String;
  P: Integer;
begin
  Result := '';
  Csv := Csv + ',';
  while Csv <> '' do
  begin
    P := Pos(',', Csv);
    Item := Trim(Copy(Csv, 1, P - 1));
    Delete(Csv, 1, P);
    if Item <> '' then
    begin
      if Result <> '' then
        Result := Result + ', ';
      Result := Result + JsonString(Item);
    end;
  end;
  Result := '[' + Result + ']';
end;

procedure AddField(var Json: String; Field: String);
begin
  if Json <> '' then
    Json := Json + ', ';
  Json := Json + Field;
end;

procedure WritePolicy();
var
  Origins, Apis, Confirm, Json, PolicyPath: String;
  ResultCode: Integer;
begin
  Origins := ExpandConstant('{param:ORIGINS|}');
  Apis := ExpandConstant('{param:APIS|}');
  Confirm := ExpandConstant('{param:CONFIRM|}');
  if (Origins = '') and (Apis = '') and (Confirm = '') then
    Exit;
  Json := '';
  if Origins <> '' then
    AddField(Json, '"allowed_origins": ' + JsonList(Origins));
  if Apis <> '' then
    AddField(Json, '"trusted_apis": ' + JsonList(Apis));
  if Confirm = '0' then
    AddField(Json, '"confirm_signing": false')
  else if Confirm <> '' then
    AddField(Json, '"confirm_signing": true');
  PolicyPath := ExpandConstant('{app}\policy.json');
  SaveStringToFile(PolicyPath, '{' + Json + '}' + #13#10, False);
  // Users can modify files under C:\ by inheritance: only Administrators and SYSTEM write the policy, Users read it.
  Exec('icacls.exe', '"' + PolicyPath + '" /inheritance:r /grant:r *S-1-5-32-544:F *S-1-5-18:F *S-1-5-32-545:R',
    '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
  begin
    if IsTaskSelected('startup') then
      RegisterAutoStartTask()
    else
      RemoveAutoStartTask();
    ApplyDefenderSettings();
    RemoveFromFirewall();
    WritePolicy();
  end;
end;

procedure CurUninstallStepChanged(UninstallStep: TUninstallStep);
var
  ResultCode: Integer;
begin
  if UninstallStep = usUninstall then
  begin
    // Stop the agent before deleting files
    Exec('taskkill.exe', '/f /im ' + '{#MyAppExeName}', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    RemoveAutoStartTask();
  end;
  if UninstallStep = usPostUninstall then
  begin
    RemoveDefenderSettings();
    RemoveFromFirewall();
    DeleteFile(ExpandConstant('{app}\policy.json'));
  end;
end;
