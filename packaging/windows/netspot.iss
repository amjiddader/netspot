; NetSpot installer for Windows 10/11 (64-bit), built with Inno Setup 6.
; Build:  iscc /DAppVersion=1.2.3 packaging\windows\netspot.iss      (the GitHub workflow does this)
; One setup file. It asks for administrator rights (UAC), installs to C:\Program Files\NetSpot, registers the
; NetSpotHelper service that does the privileged work, and adds a Start menu entry.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
; Path of netspot-helper.exe relative to the repository root (the workflow passes the one it built).
#ifndef HelperExe
  #define HelperExe "core\target\x86_64-pc-windows-gnullvm\release\netspot-helper.exe"
#endif
#define AppName "NetSpot"
#define AppExe "netspot.exe"

[Setup]
AppId={{6E7A1C52-4B0D-4C7B-9F39-5E1D2F0A8B41}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Wansaw
AppPublisherURL=https://wansaw.com
AppSupportURL=https://github.com/amjiddader/netspot
VersionInfoVersion={#AppVersion}
DefaultDirName={autopf}\NetSpot
DefaultGroupName=NetSpot
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
WizardStyle=modern
WizardImageFile=wizard-side.bmp
WizardSmallImageFile=wizard-small.bmp
SetupIconFile=netspot.ico
UninstallDisplayIcon={app}\{#AppExe}
OutputDir=..\..\build\windows
OutputBaseFilename=NetSpot-Setup-{#AppVersion}
Compression=lzma2/max
SolidCompression=yes
CloseApplications=yes
RestartApplications=no
MinVersion=10.0

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Shortcuts:"; Flags: unchecked

[Files]
; The Compose app image (NetSpot.exe, runtime, app).
Source: "..\..\desktopApp\build\compose\binaries\main\app\netspot\*"; DestDir: "{app}"; Flags: recursesubdirs createallsubdirs ignoreversion
; The helper service and the virtual network adapter driver it loads.
Source: "..\..\{#HelperExe}"; DestDir: "{app}\service"; Flags: ignoreversion
Source: "wintun.dll"; DestDir: "{app}\service"; Flags: ignoreversion

[Icons]
Name: "{group}\NetSpot"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\NetSpot"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
Filename: "{sys}\sc.exe"; Parameters: "create NetSpotHelper binPath= ""\""{app}\service\netspot-helper.exe\"""" start= auto DisplayName= ""NetSpot Helper"""; Flags: runhidden; StatusMsg: "Installing the NetSpot service..."
Filename: "{sys}\sc.exe"; Parameters: "description NetSpotHelper ""Joins Wi-Fi and creates the tunnel for the NetSpot app."""; Flags: runhidden
Filename: "{sys}\sc.exe"; Parameters: "failure NetSpotHelper reset= 60 actions= restart/2000/restart/5000/restart/10000"; Flags: runhidden
Filename: "{sys}\sc.exe"; Parameters: "start NetSpotHelper"; Flags: runhidden; StatusMsg: "Starting the NetSpot service..."
Filename: "{app}\{#AppExe}"; Description: "Open NetSpot"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{sys}\sc.exe"; Parameters: "stop NetSpotHelper"; Flags: runhidden; RunOnceId: "StopSvc"
; Removes the routes, DNS and TTL changes the helper made, then the service itself.
Filename: "{app}\service\netspot-helper.exe"; Parameters: "--cleanup"; Flags: runhidden; RunOnceId: "Cleanup"
Filename: "{sys}\sc.exe"; Parameters: "delete NetSpotHelper"; Flags: runhidden; RunOnceId: "DelSvc"

[Code]
// Upgrading: stop and remove the old service first so its files can be replaced.
procedure CurStepChanged(CurStep: TSetupStep);
var
  R: Integer;
begin
  if CurStep = ssInstall then
  begin
    Exec(ExpandConstant('{sys}\sc.exe'), 'stop NetSpotHelper', '', SW_HIDE, ewWaitUntilTerminated, R);
    Exec(ExpandConstant('{sys}\sc.exe'), 'delete NetSpotHelper', '', SW_HIDE, ewWaitUntilTerminated, R);
    Sleep(1500);
  end;
end;
