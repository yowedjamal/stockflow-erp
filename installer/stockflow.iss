; StockFlow — Inno Setup script (build: iscc installer\stockflow.iss)
#define MyAppName "StockFlow"
#define MyAppVersion "0.1.0"
#define MyAppPublisher "StockFlow"
#define MyAppURL "https://github.com/yowedjamal/stockflow-erp"

[Setup]
AppId={{A4F2C1E8-7B3D-4E5F-9A6B-1C2D3E4F5A6B}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}/issues
DefaultDirName={autopf}\StockFlow
DefaultGroupName=StockFlow
; user-mode install: no UAC prompt, lands in %LOCALAPPDATA%\Programs\StockFlow
PrivilegesRequired=lowest
OutputDir=..\dist
OutputBaseFilename=StockFlow-{#MyAppVersion}-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible

[Languages]
Name: "french"; MessagesFile: "compiler:Languages\French.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Dirs]
Name: "{userappdata}\StockFlow"

[Files]
Source: "..\target\release\best-app.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\best-server.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\LANCER-MOI.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\StockFlow"; Filename: "{app}\best-app.exe"; WorkingDir: "{userappdata}\StockFlow"
Name: "{group}\StockFlow — Serveur (a lancer en premier)"; Filename: "{app}\best-server.exe"; WorkingDir: "{userappdata}\StockFlow"
Name: "{group}\{cm:UninstallProgram,{#MyAppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\StockFlow"; Filename: "{app}\best-app.exe"; WorkingDir: "{userappdata}\StockFlow"; Tasks: desktopicon

[Run]
Filename: "{app}\best-server.exe"; Description: "Lancer le serveur StockFlow"; WorkingDir: "{userappdata}\StockFlow"; Flags: nowait postinstall skipifsilent unchecked
Filename: "{app}\best-app.exe"; Description: "Lancer StockFlow"; WorkingDir: "{userappdata}\StockFlow"; Flags: nowait postinstall skipifsilent unchecked
