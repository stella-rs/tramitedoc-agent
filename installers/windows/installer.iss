; Same AppId as 1.x: 2.x installs over it (cleaning its firewall rule and AV exclusion) and 1.x can roll back.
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
; With the startup task the installer already starts the agent (StartAgent) in the open sessions.
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent; Check: not IsTaskSelected('startup')

[Registry]
; Old installers wrote this HKCU Run key for the admin user, pinning the agent to that user's folders/cert store.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueName: "TramitedocAgent"; Flags: deletevalue

[Code]
const
  TaskName = 'TramitedocAgent';
  UpdateTaskName = 'TramitedocAgentUpdate';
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
  // SEM_NOGPFAULTERRORBOX hides the WER dialog when an AV/EDR-injected DLL crashes child processes (0xc0000142).
  SetErrorMode(SEM_FAILCRITICALERRORS or SEM_NOGPFAULTERRORBOX);

  // Remove the scheduled task NOW so its triggers can't revive the agent mid-install; ssPostInstall recreates it.
  RemoveAutoStartTask();

  // taskkill may not release the exe: retry kill+delete ~10s; {app} isn't ready yet, so use compile-time {#MyAppDir}.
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
  // Task for ANY user (S-1-5-32-545) on logon/switch/unlock; Parallel is safe: agent mutex and WS bind dedupe.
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

// SYSTEM task running "tramitedoc-agent.exe update" 15 min after boot and every 6 h; the agent decides (policy auto_update).
function BuildUpdateTaskXML(ExePath: String): String;
begin
  Result :=
    '<?xml version="1.0" encoding="UTF-16"?>' + #13#10 +
    '<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">' + #13#10 +
    '  <Triggers>' + #13#10 +
    '    <BootTrigger><Enabled>true</Enabled><Delay>PT15M</Delay></BootTrigger>' + #13#10 +
    '    <TimeTrigger><Enabled>true</Enabled><StartBoundary>2026-01-01T10:00:00</StartBoundary>' +
    '<Repetition><Interval>PT6H</Interval></Repetition><RandomDelay>PT1H</RandomDelay></TimeTrigger>' + #13#10 +
    '  </Triggers>' + #13#10 +
    '  <Principals>' + #13#10 +
    '    <Principal id="Author"><UserId>S-1-5-18</UserId><RunLevel>HighestAvailable</RunLevel></Principal>' + #13#10 +
    '  </Principals>' + #13#10 +
    '  <Settings>' + #13#10 +
    '    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>' + #13#10 +
    '    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>' + #13#10 +
    '    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>' + #13#10 +
    '    <StartWhenAvailable>true</StartWhenAvailable>' + #13#10 +
    '    <RunOnlyIfNetworkAvailable>true</RunOnlyIfNetworkAvailable>' + #13#10 +
    '    <ExecutionTimeLimit>PT1H</ExecutionTimeLimit>' + #13#10 +
    '  </Settings>' + #13#10 +
    '  <Actions Context="Author">' + #13#10 +
    '    <Exec><Command>' + ExePath + '</Command><Arguments>update</Arguments></Exec>' + #13#10 +
    '  </Actions>' + #13#10 +
    '</Task>';
end;

procedure RegisterUpdateTask();
var
  XmlPath: String;
  ResultCode: Integer;
begin
  XmlPath := ExpandConstant('{tmp}\tramitedoc-update-task.xml');
  SaveStringToFile(XmlPath, BuildUpdateTaskXML(ExpandConstant('{app}\{#MyAppExeName}')), False);
  Exec('schtasks.exe', '/Create /TN "' + UpdateTaskName + '" /XML "' + XmlPath + '" /F',
    '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

procedure RemoveUpdateTask();
var
  ResultCode: Integer;
begin
  Exec('schtasks.exe', '/Delete /TN "' + UpdateTaskName + '" /F', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

// A SYSTEM task runs {app}\tramitedoc-agent.exe, and C:\ lets users modify subfolders by inheritance:
// only Administrators and SYSTEM may write {app}; Users read and execute. Children are reset to inherit that.
procedure LockDownAppDir();
var
  ResultCode: Integer;
begin
  Exec('icacls.exe', '"' + ExpandConstant('{app}') + '" /inheritance:r /grant:r *S-1-5-32-544:(OI)(CI)F *S-1-5-18:(OI)(CI)F *S-1-5-32-545:(OI)(CI)RX',
    '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec('icacls.exe', '"' + ExpandConstant('{app}') + '\*" /reset /T /C /Q',
    '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  // Files a user created there before keep that user as owner (who could change the ACL back): Administrators own all.
  Exec('icacls.exe', '"' + ExpandConstant('{app}') + '" /setowner *S-1-5-32-544 /T /C /Q',
    '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

// Controlled Folder Access: allow agent, ONLYOFFICE and Word via HKLM64 keys (powershell.exe fails under some EDRs).
const
  CfaAllowedAppsKey = 'SOFTWARE\Microsoft\Windows Defender\Windows Defender Exploit Guard\Controlled Folder Access\AllowedApplications';
  DefenderExclusionPathsKey = 'SOFTWARE\Microsoft\Windows Defender\Exclusions\Paths';

procedure AllowThroughCFAIfExists(ExePath: String);
begin
  if FileExists(ExePath) then
    RegWriteDWordValue(HKLM64, CfaAllowedAppsKey, ExePath, 0);
end;

// 1.x excluded {app} from AV (its packed exe tripped heuristics); the native binary doesn't need it, so remove it.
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

// policy.json (overrides config.json) from /ORIGINS="https://a,https://b" /APIS="https://api" /CONFIRM=0|1 /CONTACT=email; else kept.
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
  Origins, Apis, Confirm, Contact, UpdateUrl, Channel, AutoUpdate, AllowUnsigned, Json, PolicyPath: String;
  ResultCode: Integer;
begin
  Origins := ExpandConstant('{param:ORIGINS|}');
  Apis := ExpandConstant('{param:APIS|}');
  Confirm := ExpandConstant('{param:CONFIRM|}');
  Contact := ExpandConstant('{param:CONTACT|}');
  UpdateUrl := ExpandConstant('{param:UPDATE_URL|}');
  Channel := ExpandConstant('{param:CHANNEL|}');
  AutoUpdate := ExpandConstant('{param:AUTOUPDATE|}');
  AllowUnsigned := ExpandConstant('{param:ALLOW_UNSIGNED|}');
  if (Origins = '') and (Apis = '') and (Confirm = '') and (Contact = '') and (UpdateUrl = '') and (Channel = '')
    and (AutoUpdate = '') and (AllowUnsigned = '') then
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
  if Contact <> '' then
    AddField(Json, '"contact_email": ' + JsonString(Contact));
  if UpdateUrl <> '' then
    AddField(Json, '"update_url": ' + JsonString(UpdateUrl));
  if Channel <> '' then
    AddField(Json, '"update_channel": ' + JsonString(Channel));
  if AutoUpdate = '0' then
    AddField(Json, '"auto_update": false')
  else if AutoUpdate <> '' then
    AddField(Json, '"auto_update": true');
  if AllowUnsigned = '1' then
    AddField(Json, '"allow_unsigned_updates": true')
  else if AllowUnsigned <> '' then
    AddField(Json, '"allow_unsigned_updates": false');
  PolicyPath := ExpandConstant('{app}\policy.json');
  SaveStringToFile(PolicyPath, '{' + Json + '}' + #13#10, False);
  // Users can modify files under C:\ by inheritance: only Administrators and SYSTEM write the policy, Users read it.
  Exec('icacls.exe', '"' + PolicyPath + '" /inheritance:r /grant:r *S-1-5-32-544:F *S-1-5-18:F *S-1-5-32-545:R',
    '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

// Waits up to 30 s for the agent to listen on 8765. It only speaks WebSocket and drops a plain HTTP
// request without an answer, so a TCP connection is the check (PowerShell, no extra tools needed).
function WaitForAgent(): Boolean;
var
  ResultCode: Integer;
begin
  Result := Exec('powershell.exe',
    '-NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "' +
    'for ($i = 0; $i -lt 60; $i++) { $c = New-Object Net.Sockets.TcpClient; ' +
    'try { $c.Connect(''127.0.0.1'', 8765); $c.Close(); exit 0 } catch { $c.Dispose() }; ' +
    'Start-Sleep -Milliseconds 500 }; exit 1"',
    '', SW_HIDE, ewWaitUntilTerminated, ResultCode) and (ResultCode = 0);
end;

// Starts the agent through the startup task (in the users' sessions, never as this elevated installer)
// and waits up to 30 s until it answers, so the SGD page finds it right away. Defender may delay the
// first start of a new .exe.
procedure StartAgent();
var
  ResultCode: Integer;
begin
  WizardForm.StatusLabel.Caption := 'Iniciando el agente de firma...';
  if not Exec('schtasks.exe', '/Run /TN "' + TaskName + '"', '', SW_HIDE, ewWaitUntilTerminated, ResultCode)
    or (ResultCode <> 0) then
  begin
    Log(Format('No se pudo iniciar la tarea %s (codigo %d)', [TaskName, ResultCode]));
    Exit;
  end;
  if WaitForAgent() then
    Log('El agente responde en el puerto 8765')
  else
    Log('El agente no respondio en 30 s (sin sesion de usuario abierta o aun iniciando)');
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
    LockDownAppDir();
    WritePolicy();
    RegisterUpdateTask();
    if IsTaskSelected('startup') then
      StartAgent();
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
    RemoveUpdateTask();
  end;
  if UninstallStep = usPostUninstall then
  begin
    RemoveDefenderSettings();
    RemoveFromFirewall();
    DeleteFile(ExpandConstant('{app}\policy.json'));
    DelTree(ExpandConstant('{app}\updates'), True, True, True);
  end;
end;
