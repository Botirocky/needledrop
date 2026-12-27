#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{6B0D5C1E-5B0A-4E0B-9C61-2E7A53F1D9A4}
AppName=Needledrop
AppVersion={#AppVersion}
AppPublisher=Botirocky
AppPublisherURL=https://github.com/Botirocky/needledrop
DefaultDirName={autopf}\Needledrop
DefaultGroupName=Needledrop
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\..\dist
OutputBaseFilename=needledrop-setup-windows-x86_64
SetupIconFile=..\..\assets\needledrop.ico
UninstallDisplayIcon={app}\needledrop.exe
UninstallDisplayName=Needledrop
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[InstallDelete]
Type: files; Name: "{app}\zengo.exe"
Type: files; Name: "{autoprograms}\Zengő.lnk"
Type: files; Name: "{autodesktop}\Zengő.lnk"

[Files]
Source: "..\..\target\release\needledrop.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\assets\fonts\OFL.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Needledrop"; Filename: "{app}\needledrop.exe"
Name: "{autodesktop}\Needledrop"; Filename: "{app}\needledrop.exe"; Tasks: desktopicon

[Registry]
Root: HKA; Subkey: "Software\Classes\Applications\needledrop.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "Needledrop"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\needledrop.exe\shell\open\command"; ValueType: string; ValueData: """{app}\needledrop.exe"" ""%1"""

[Run]
Filename: "{app}\needledrop.exe"; Description: "{cm:LaunchProgram,Needledrop}"; Flags: nowait postinstall skipifsilent
