; installer.iss — the recipe Inno Setup uses to make HexaView-Setup.exe.
; Lines starting with ; are comments.
; Build it with:  .\build-installer.ps1

#define AppName "HexaView"
#define AppVersion "0.1.0"

[Setup]
; A fixed ID, so a newer installer updates the same app instead of adding a second one.
AppId={{B7D40C16-52E9-4C0A-A3F4-91D86E2B7C58}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=HexaView
; Install just for this user: no admin prompt.
; {autopf} becomes C:\Users\<you>\AppData\Local\Programs
PrivilegesRequired=lowest
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
OutputDir=dist
OutputBaseFilename=HexaView-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\hexaview.exe

[Tasks]
Name: "desktopicon"; Description: "Make a desktop shortcut"; Flags: unchecked

[Files]
; The whole app is this one file.
Source: "target\release\hexaview.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\hexaview.exe"; WorkingDir: "{app}"
Name: "{group}\Uninstall {#AppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\hexaview.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\hexaview.exe"; Description: "Start HexaView now"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent

[Registry]
; The app itself adds this "Open with" entry when asked to. Uninstalling removes it.
Root: HKCU; Subkey: "Software\Classes\Applications\hexaview.exe"; Flags: dontcreatekey uninsdeletekey
