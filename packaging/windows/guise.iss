; Inno Setup script for the Guise installer. Build with: ISCC /DVersion=0.2.3 packaging\windows\guise.iss
#ifndef Version
  #define Version "0.0.0"
#endif

[Setup]
AppId={{8C5D2B1E-3F4A-4E6B-9D7C-1A2B3C4D5E6F}
AppName=Guise
AppVersion={#Version}
AppVerName=Guise {#Version}
AppPublisher=Guise
AppPublisherURL=https://github.com/Dodothereal/guise
AppSupportURL=https://github.com/Dodothereal/guise/issues
DefaultDirName={localappdata}\Programs\Guise
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
OutputDir=..\..\dist
OutputBaseFilename=Guise-{#Version}-windows-x64-setup
SetupIconFile=..\..\assets\icon\guise.ico
UninstallDisplayIcon={app}\guise.exe
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked

[Files]
Source: "..\..\target\release\guise.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Guise"; Filename: "{app}\guise.exe"
Name: "{autodesktop}\Guise"; Filename: "{app}\guise.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\guise.exe"; Description: "Open Guise"; Flags: nowait postinstall skipifsilent
