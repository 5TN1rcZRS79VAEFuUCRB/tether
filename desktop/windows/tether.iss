; The Windows installer, built with Inno Setup 6 from the folder bundle.ps1
; makes:
;
;   iscc /DVersion=0.2.8 /DBundle=..\..\dist\Tether desktop\windows\tether.iss
;
; It installs for the current user only (no administrator prompt) and never
; touches Tether's data, so upgrading or uninstalling keeps your account.

#ifndef Version
  #define Version "0.0.0"
#endif
#ifndef Bundle
  #define Bundle "..\..\dist\Tether"
#endif

[Setup]
; Never change AppId: it's how a new version finds the installed one.
AppId={{03773908-05C2-4E94-9AC0-3A8196E468E5}
AppName=Tether
AppVersion={#Version}
AppVerName=Tether {#Version}
AppPublisher=Tether
AppPublisherURL=https://github.com/5TN1rcZRS79VAEFuUCRB/tether
AppSupportURL=https://github.com/5TN1rcZRS79VAEFuUCRB/tether/issues
VersionInfoVersion={#Version}
DefaultDirName={localappdata}\Programs\Tether
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
DisableDirPage=yes
DisableReadyPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputDir=..\..\dist
OutputBaseFilename=Tether-{#Version}-setup
SetupIconFile=tether.ico
UninstallDisplayIcon={app}\bin\tether.exe
UninstallDisplayName=Tether
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
; Close a running Tether so its files can be replaced, then start it again.
CloseApplications=force
RestartApplications=no

[Tasks]
Name: desktopicon; Description: "Put Tether on the desktop"; Flags: unchecked

[InstallDelete]
; Program files only: a new version brings its own complete set.
Type: filesandordirs; Name: "{app}\bin"
Type: filesandordirs; Name: "{app}\lib"
Type: filesandordirs; Name: "{app}\libexec"
Type: filesandordirs; Name: "{app}\share"
Type: filesandordirs; Name: "{app}\etc"

[Files]
Source: "{#Bundle}\*"; DestDir: "{app}"; Flags: recursesubdirs createallsubdirs ignoreversion

[Icons]
; The same app id the program gives itself, so Windows groups its windows
; and notifications under this shortcut's name and icon.
Name: "{autoprograms}\Tether"; Filename: "{app}\bin\tether.exe"; AppUserModelID: "xyz._3500000.Tether"
Name: "{autodesktop}\Tether"; Filename: "{app}\bin\tether.exe"; AppUserModelID: "xyz._3500000.Tether"; Tasks: desktopicon

[Run]
Filename: "{app}\bin\tether.exe"; Description: "Open Tether"; Flags: nowait postinstall skipifsilent
