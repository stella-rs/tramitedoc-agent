; Inno Setup Script para Tramitedoc Agent
;
; AgentFlavor: "python" (por defecto, release.yml) o "rust" (release-rust.yml:
; iscc /DAgentFlavor=rust). Mismo AppId: la version Rust se instala encima de
; la Python, y la Python encima de la Rust (rollback).
#ifndef AgentFlavor
  #define AgentFlavor "python"
#endif
#define MyAppName "Tramitedoc Agent"
#define MyAppVersion "PLACEHOLDER_VERSION"
#define MyAppPublisher "Gobierno Regional de Ayacucho - OTIC"
#define MyAppURL "https://sgd.regionayacucho.gob.pe"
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
; Cerrar automaticamente si esta abierto
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "startup"; Description: "Iniciar con Windows"; GroupDescription: "Opciones de ejecucion:"

[Files]
Source: "..\..\dist\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
; Fuente: siempre actualizar
Source: "..\..\configs\assets\LiberationSans-Regular.ttf"; DestDir: "{app}\assets"; Flags: ignoreversion
; Logos: solo instalar si no existen (preservar personalizaciones de cada entidad)
Source: "..\..\configs\assets\logo.png"; DestDir: "{app}\assets"; Flags: onlyifdoesntexist
Source: "..\..\configs\assets\logo-vb.png"; DestDir: "{app}\assets"; Flags: onlyifdoesntexist

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyIcon}"
Name: "{commondesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon; IconFilename: "{app}\{#MyIcon}"

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[Registry]
; Limpieza de instalaciones previas: la version anterior escribia esta clave
; en el hive HKCU de quien ejecutaba el instalador (normalmente un admin),
; lo que dejaba al agente "pegado" a las carpetas y al almacen de
; certificados de ese usuario para todos los demas que usaran la maquina.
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
  // En algunas maquinas de la red (con antivirus/EDR que inyecta su propio
  // proveedor AMSI u otra DLL en cada proceso nuevo) powershell.exe termina
  // fallando al iniciar con "0xc0000142 - la aplicacion no se pudo iniciar
  // correctamente". Eso en si mismo no rompe la instalacion (las llamadas a
  // Add-MpPreference son best-effort, sin ellas el agente simplemente queda
  // sin esas excepciones de Defender en esa maquina puntual), pero Windows
  // Error Reporting muestra un dialogo modal de "powershell.exe - Error de la
  // aplicacion" que asusta al usuario y detiene el asistente hasta que le da
  // clic a Aceptar. SEM_NOGPFAULTERRORBOX suprime ese dialogo (para este
  // proceso y los que lance despues, como netsh/schtasks/powershell) sin
  // cambiar el resultado real de la instalacion.
  SetErrorMode(SEM_FAILCRITICALERRORS or SEM_NOGPFAULTERRORBOX);

  // Eliminar la tarea programada YA, no solo al final (ssPostInstall): mientras
  // dura el asistente (que puede tardar minutos si el usuario se demora en las
  // paginas) sus disparadores (LogonTrigger, ConsoleConnect, SessionUnlock)
  // siguen activos y podrian revivir el agente a mitad de la instalacion.
  // Se vuelve a crear en ssPostInstall una vez que ya no hay riesgo.
  RemoveAutoStartTask();

  // taskkill dispara la terminacion pero NO garantiza que el proceso ya
  // haya soltado el handle sobre el exe (arranque de un hijo del bootloader
  // onefile, antivirus escaneandolo, etc.). Un solo intento y seguir de
  // inmediato deja una ventana de carrera real: la extraccion falla con
  // "DeleteFile fallo; codigo 5. Acceso denegado" si el archivo sigue
  // bloqueado en ese instante. Por eso aca se reintenta taskkill y se
  // verifica el borrado (la misma operacion que hara [Files] despues) hasta
  // confirmar que el archivo quedo libre, con un tope de ~10s antes de
  // seguir de todos modos (el flujo normal de Inno con Reintentar/Omitir
  // queda como ultimo respaldo si el bloqueo persiste mas de eso).
  // {app} todavia no esta inicializado en InitializeSetup; como DisableDirPage=yes
  // fija el destino a {#MyAppDir} de forma no interactiva, se puede usar el
  // literal directamente (sustituido en tiempo de compilacion).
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
  // Tarea programada (no clave de registro HKCU) para que el agente arranque
  // en el contexto de CUALQUIER usuario que use la maquina, no solo el que
  // instalo el programa. Se dispara en tres casos:
  //   - LogonTrigger: inicio de sesion normal (logon/logout completo)
  //   - SessionStateChangeTrigger ConsoleConnect: Cambio Rapido de Usuario
  //     (Fast User Switching), donde la sesion anterior sigue abierta
  //   - SessionStateChangeTrigger SessionUnlock: desbloqueo de estacion
  // El principal es el grupo "Users" (S-1-5-32-545), por lo que cada
  // ejecucion corre con el token de la sesion activa: sus propias carpetas
  // y su propio almacen de certificados de Windows.
  // MultipleInstancesPolicy=Parallel: IgnoreNew descarta el trigger de una
  // sesion si otra instancia (de OTRA sesion) sigue cerrando; con Parallel
  // se permite arrancar igual. Los duplicados dentro de la MISMA sesion los
  // evita el mutex de main.py, y el solape breve de puerto lo absorbe el
  // retry de bind en server.py.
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

// El agente lee/firma/escribe por defecto en Documentos\TDOCUMENTOS, y esa
// carpeta esta en la lista de carpetas protegidas por defecto de "Acceso
// controlado a la carpeta" (proteccion antiransomware de Defender). CFA no
// confia en un exe solo por estar firmado digitalmente: si el usuario tiene
// esa proteccion activada (la config recomendada, no queremos pedirle que la
// apague) el agente queda bloqueado al intentar guardar el PDF firmado. El
// usuario tampoco firma el .docx/.pdf directamente: lo edita y guarda primero
// con ONLYOFFICE Desktop Editors (editors.exe/x2t.exe) o con Microsoft Word
// (WINWORD.EXE) hacia esa misma carpeta protegida, asi que hace falta
// autorizar tambien esos programas (si estan instalados; si no, se ignoran)
// para que el flujo completo editar->guardar->firmar funcione sin que el
// usuario tenga que ir a desactivar la proteccion contra ransomware.
//
// Add-MpPreference/Remove-MpPreference solo son la fachada de PowerShell de
// estas dos claves de registro (documentadas y usadas asi por plantillas GPO
// de la propia Microsoft). Escribirlas directamente evita lanzar
// powershell.exe por completo: en varias maquinas de la red, powershell.exe
// no logra ni siquiera iniciar (falla con 0xc0000142, "DLL init failed",
// probablemente por un antivirus/EDR inyectandose en todo proceso nuevo), y
// ni SetErrorMode ni desactivar la UI de Windows Error Reporting evitan el
// aviso porque no es Windows quien lo muestra: es el propio agente de
// seguridad tapando el fallo con su propio dialogo. Sin powershell.exe de por
// medio, ese fallo deja de poder ocurrir. Se usa HKLM64 explicitamente porque
// Defender lee estas claves de la vista de 64 bits del registro, y el
// instalador corre en modo 32 bits (WOW64 redirigiria a HKLM32 si se usara
// HKLM a secas).
const
  CfaAllowedAppsKey = 'SOFTWARE\Microsoft\Windows Defender\Windows Defender Exploit Guard\Controlled Folder Access\AllowedApplications';
  DefenderExclusionPathsKey = 'SOFTWARE\Microsoft\Windows Defender\Exclusions\Paths';

procedure AllowThroughCFAIfExists(ExePath: String);
begin
  if FileExists(ExePath) then
    RegWriteDWordValue(HKLM64, CfaAllowedAppsKey, ExePath, 0);
end;

// La exclusion de antivirus solo hace falta para el .exe onefile de
// PyInstaller (heuristicas de "malware empaquetado"). El binario Rust no es
// un empaquetado: no se excluye la carpeta y se quita la exclusion que pudo
// dejar la version Python.
procedure RemoveDefenderExclusion();
begin
  RegDeleteValue(HKLM64, DefenderExclusionPathsKey, ExpandConstant('{app}'));
end;

procedure ApplyDefenderSettings();
begin
  // Agente
  RegWriteDWordValue(HKLM64, CfaAllowedAppsKey, ExpandConstant('{app}\{#MyAppExeName}'), 0);
  // ONLYOFFICE Desktop Editors: Click-to-Run/clasico, 32 y 64 bits
  AllowThroughCFAIfExists('C:\Program Files\ONLYOFFICE\DesktopEditors\editors.exe');
  AllowThroughCFAIfExists('C:\Program Files\ONLYOFFICE\DesktopEditors\x2t.exe');
  AllowThroughCFAIfExists('C:\Program Files\ONLYOFFICE\DesktopEditors\converter\x2t.exe');
  AllowThroughCFAIfExists('C:\Program Files (x86)\ONLYOFFICE\DesktopEditors\editors.exe');
  AllowThroughCFAIfExists('C:\Program Files (x86)\ONLYOFFICE\DesktopEditors\x2t.exe');
  AllowThroughCFAIfExists('C:\Program Files (x86)\ONLYOFFICE\DesktopEditors\converter\x2t.exe');
  // Microsoft Word: Click-to-Run (M365 / Office 2019-2024) y MSI clasico,
  // Office 2013 (15) en adelante, 32 y 64 bits
  AllowThroughCFAIfExists('C:\Program Files\Microsoft Office\root\Office16\WINWORD.EXE');
  AllowThroughCFAIfExists('C:\Program Files (x86)\Microsoft Office\root\Office16\WINWORD.EXE');
  AllowThroughCFAIfExists('C:\Program Files\Microsoft Office\Office16\WINWORD.EXE');
  AllowThroughCFAIfExists('C:\Program Files (x86)\Microsoft Office\Office16\WINWORD.EXE');
  AllowThroughCFAIfExists('C:\Program Files\Microsoft Office\Office15\WINWORD.EXE');
  AllowThroughCFAIfExists('C:\Program Files (x86)\Microsoft Office\Office15\WINWORD.EXE');
#if AgentFlavor == "python"
  // Aparte de CFA (que protege carpetas), Defender tambien puede poner el exe
  // mismo en cuarentena: los binarios de un solo archivo (PyInstaller/Nuitka)
  // disparan heuristicas de "posible malware empaquetado" con frecuencia,
  // firma digital incluida. La exclusion evita tanto la cuarentena como el
  // escaneo continuo de la carpeta de instalacion en cada arranque del agente.
  RegWriteDWordValue(HKLM64, DefenderExclusionPathsKey, ExpandConstant('{app}'), 0);
#else
  RemoveDefenderExclusion();
#endif
end;

procedure RemoveDefenderSettings();
begin
  RegDeleteValue(HKLM64, CfaAllowedAppsKey, ExpandConstant('{app}\{#MyAppExeName}'));
  RegDeleteValue(HKLM64, DefenderExclusionPathsKey, ExpandConstant('{app}'));
end;

// El agente escucha su WebSocket en 0.0.0.0 (todas las interfaces), no solo
// loopback (server.py, _bind_with_retry). Windows muestra el dialogo de
// Firewall la primera vez que se abre el puerto, y en equipos de dominio con
// GPO que oculta ese dialogo la conexion queda bloqueada sin aviso. Se crea
// la regla de antemano para que quede permitido en todos los perfiles de red
// desde la primera ejecucion.
procedure AllowThroughFirewall();
var
  ResultCode: Integer;
  ExePath: String;
begin
  ExePath := ExpandConstant('{app}\{#MyAppExeName}');
  Exec('netsh.exe',
    'advfirewall firewall add rule name="Tramitedoc Agent" dir=in action=allow program="' + ExePath + '" enable=yes profile=any',
    '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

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

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
  begin
    if IsTaskSelected('startup') then
      RegisterAutoStartTask()
    else
      RemoveAutoStartTask();
    ApplyDefenderSettings();
#if AgentFlavor == "python"
    AllowThroughFirewall();
#else
    // La version Rust escucha solo en 127.0.0.1 (el firewall no filtra
    // loopback): se quita la regla de entrada que creaba la version Python.
    RemoveFromFirewall();
#endif
  end;
end;

procedure CurUninstallStepChanged(UninstallStep: TUninstallStep);
var
  ResultCode: Integer;
begin
  if UninstallStep = usUninstall then
  begin
    // Detener el agente antes de eliminar los archivos
    Exec('taskkill.exe', '/f /im ' + '{#MyAppExeName}', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    RemoveAutoStartTask();
  end;
  if UninstallStep = usPostUninstall then
  begin
    RemoveDefenderSettings();
    RemoveFromFirewall();
  end;
end;
