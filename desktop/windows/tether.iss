; The Windows installer, built with Inno Setup 6 from the folder bundle.ps1
; makes:
;
;   iscc /DVersion=0.2.52 /DBundle=..\..\dist\Tether desktop\windows\tether.iss
;
; It installs for the current user only (no administrator prompt), in a
; folder they can choose the first time (any drive), and never touches
; Tether's data, so upgrading or uninstalling keeps your account.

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
; The folder page shows on the first install only; updates reuse the folder.
DisableDirPage=auto
UsePreviousAppDir=yes
; NextButtonClick below decides which existing folders are fine.
DirExistsWarning=no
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
; and notifications under this shortcut's name and icon. The other one is
; what Windows tells when a notification is clicked (notify/windows.rs).
Name: "{autoprograms}\Tether"; Filename: "{app}\bin\tether.exe"; AppUserModelID: "xyz._3500000.Tether"; AppUserModelToastActivatorCLSID: "BBA6F876-ABE2-44F9-802E-3E53BD94C3B7"
Name: "{autodesktop}\Tether"; Filename: "{app}\bin\tether.exe"; AppUserModelID: "xyz._3500000.Tether"; AppUserModelToastActivatorCLSID: "BBA6F876-ABE2-44F9-802E-3E53BD94C3B7"; Tasks: desktopicon

[Registry]
; Tether writes these itself when it starts; uninstalling takes them along.
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\xyz._3500000.Tether"; Flags: dontcreatekey uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\CLSID\{{BBA6F876-ABE2-44F9-802E-3E53BD94C3B7}"; Flags: dontcreatekey uninsdeletekey

[Run]
Filename: "{app}\bin\tether.exe"; Description: "Open Tether"; Flags: nowait postinstall skipifsilent
; Tether updating itself (desktop/src/update.rs) runs this silently.
Filename: "{app}\bin\tether.exe"; Flags: nowait skipifnotsilent

[Code]
// Each update deletes the folders bin, lib, libexec, share and etc in the
// install folder (see [InstallDelete]), so Tether gets a folder of its own:
// a new or empty one, or the one it's already in. Never, say, D:\ itself.
function FolderIsEmpty(Dir: String): Boolean;
var
  Found: TFindRec;
begin
  Result := True;
  if FindFirst(AddBackslash(Dir) + '*', Found) then
  begin
    try
      repeat
        if (Found.Name <> '.') and (Found.Name <> '..') then
          Result := False;
      until (not Result) or (not FindNext(Found));
    finally
      FindClose(Found);
    end;
  end;
end;

// Without administrator rights, only some folders can be written to (not
// Program Files, for one). Try it rather than fail halfway through.
function CanWriteTo(Dir: String): Boolean;
var
  Made: Boolean;
  Probe: String;
begin
  Made := False;
  if not DirExists(Dir) then
  begin
    if not ForceDirectories(Dir) then
    begin
      Result := False;
      exit;
    end;
    Made := True;
  end;
  Probe := AddBackslash(Dir) + 'tether-setup-check.tmp';
  Result := SaveStringToFile(Probe, 'check', False);
  DeleteFile(Probe);
  if Made then
    RemoveDir(Dir);
end;

function NextButtonClick(CurPageID: Integer): Boolean;
var
  Dir: String;
begin
  Result := True;
  if CurPageID <> wpSelectDir then
    exit;
  Dir := RemoveBackslashUnlessRoot(WizardDirValue);
  if DirExists(Dir) and not FileExists(AddBackslash(Dir) + 'bin\tether.exe') and not FolderIsEmpty(Dir) then
  begin
    MsgBox('That folder already has other things in it. Choose a new or empty folder for Tether, for example ' +
      AddBackslash(Dir) + 'Tether.', mbError, MB_OK);
    Result := False;
  end
  else if not CanWriteTo(Dir) then
  begin
    MsgBox('Tether can''t install there without administrator rights. Choose a folder you can write to, ' +
      'for example D:\Tether, or one in your user folder.', mbError, MB_OK);
    Result := False;
  end;
end;
