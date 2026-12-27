#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{6B0D5C1E-5B0A-4E0B-9C61-2E7A53F1D9A4}
AppName=Zengő
AppVersion={#AppVersion}
AppPublisher=Botirocky
AppPublisherURL=https://github.com/Botirocky/zengo
DefaultDirName={autopf}\Zengo
DefaultGroupName=Zengő
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\..\dist
OutputBaseFilename=zengo-telepito-windows-x86_64
SetupIconFile=..\..\assets\zengo.ico
UninstallDisplayIcon={app}\zengo.exe
UninstallDisplayName=Zengő
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes

[Languages]
Name: "hu"; MessagesFile: "compiler:Languages\Hungarian.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\..\target\release\zengo.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\assets\fonts\OFL.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Zengő"; Filename: "{app}\zengo.exe"
Name: "{autodesktop}\Zengő"; Filename: "{app}\zengo.exe"; Tasks: desktopicon

[Registry]
Root: HKA; Subkey: "Software\Classes\Applications\zengo.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "Zengő"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\zengo.exe\shell\open\command"; ValueType: string; ValueData: """{app}\zengo.exe"" ""%1"""

[Run]
Filename: "{app}\zengo.exe"; Description: "{cm:LaunchProgram,Zengő}"; Flags: nowait postinstall skipifsilent
