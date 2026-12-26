; The Windows installer, built with Inno Setup 6 from the folder bundle.ps1
; makes:
;
;   iscc /DVersion=0.2.56 /DBundle=..\..\dist\Tether desktop\windows\tether.iss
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
; One that updates itself asks not to (/NOCLOSEAPPLICATIONS): it runs until the
; new one is all here, and then quits by itself.
CloseApplications=force
RestartApplications=no
; One at a time.
SetupMutex=Local\xyz._3500000.Tether.setup

[Tasks]
Name: desktopicon; Description: "Put Tether on the desktop"; Flags: unchecked

[InstallDelete]
; From one that was cut off.
Type: filesandordirs; Name: "{app}\new"
Type: filesandordirs; Name: "{app}\old"
Type: files; Name: "{app}\is-*.tmp"

[Files]
; Beside the Tether that's there, which stays whole until this one is all
; here and takes its place (PutInPlace below). A full disk, a virus scanner
; or a computer that's switched off never leaves someone without one.
Source: "{#Bundle}\*"; DestDir: "{app}\new"; Flags: recursesubdirs createallsubdirs ignoreversion

[UninstallDelete]
; Program files only.
Type: filesandordirs; Name: "{app}\new"
Type: filesandordirs; Name: "{app}\old"
Type: files; Name: "{app}\is-*.tmp"
Type: filesandordirs; Name: "{app}\bin"
Type: filesandordirs; Name: "{app}\lib"
Type: filesandordirs; Name: "{app}\libexec"
Type: filesandordirs; Name: "{app}\share"
Type: filesandordirs; Name: "{app}\etc"

[Icons]
; The same app id the program gives itself, so Windows groups its windows
; and notifications under this shortcut's name and icon. The other one is
; what Windows tells when a notification is clicked (notify/windows.rs).
Name: "{autoprograms}\Tether"; Filename: "{app}\bin\tether.exe"; AppUserModelID: "xyz._3500000.Tether"; AppUserModelToastActivatorCLSID: "BBA6F876-ABE2-44F9-802E-3E53BD94C3B7"
Name: "{autodesktop}\Tether"; Filename: "{app}\bin\tether.exe"; AppUserModelID: "xyz._3500000.Tether"; AppUserModelToastActivatorCLSID: "BBA6F876-ABE2-44F9-802E-3E53BD94C3B7"; Tasks: desktopicon

[Registry]
; Tether writes these itself: the first two when it starts, the last when it's
; to start with Windows. Uninstalling takes them along.
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\xyz._3500000.Tether"; Flags: dontcreatekey uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\CLSID\{{BBA6F876-ABE2-44F9-802E-3E53BD94C3B7}"; Flags: dontcreatekey uninsdeletekey
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Tether"; Flags: dontcreatekey uninsdeletevalue

[Run]
; Tether updating itself (desktop/src/update.rs) runs this silently: then
; it's started below.
Filename: "{app}\bin\tether.exe"; Description: "Open Tether"; Flags: nowait postinstall skipifsilent; Check: InPlace

[Code]
// Each update replaces the folders bin, lib, libexec, share and etc in the
// install folder (see PutInPlace), so Tether gets a folder of its own:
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

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  // An update has nothing to ask.
  Result := (PageID = wpSelectTasks) and FileExists(AddBackslash(WizardDirValue) + 'bin\tether.exe');
end;

// That a running Tether is closed for its update is nothing to ask either.
procedure CurPageChanged(PageID: Integer);
begin
  if (PageID = wpPreparing) and WizardForm.PreparingYesRadio.Visible then
    WizardForm.NextButton.OnClick(WizardForm.NextButton);
end;

const
  // What a running Tether holds (desktop/src/one_copy.rs).
  Running = 'Local\xyz._3500000.Tether';
  Again = 'Software\Microsoft\Windows\CurrentVersion\RunOnce';

var
  Began, Replaced: Boolean;

function CreateFile(Name: String; Access, Share: DWORD; Security: LongWord; How, Flags: DWORD; Like: THandle): THandle;
  external 'CreateFileW@kernel32.dll stdcall';
function FlushFileBuffers(Handle: THandle): BOOL;
  external 'FlushFileBuffers@kernel32.dll stdcall';
function CloseHandle(Handle: THandle): BOOL;
  external 'CloseHandle@kernel32.dll stdcall';

// Windows writes files down when it gets to it. Without what's in these, a
// computer that loses its power in the next minute would have no Tether.
procedure WriteDown(Dir: String);
var
  Found: TFindRec;
  Handle: THandle;
begin
  if FindFirst(Dir + '\*', Found) then
  begin
    try
      repeat
        if (Found.Attributes and FILE_ATTRIBUTE_DIRECTORY) <> 0 then
        begin
          if (Found.Name <> '.') and (Found.Name <> '..') then
            WriteDown(Dir + '\' + Found.Name);
        end
        else
        begin
          // To write to it, whoever else has it open.
          Handle := CreateFile(Dir + '\' + Found.Name, $40000000, 7, 0, 3, 0, 0);
          if Handle <> $FFFFFFFF then
          begin
            FlushFileBuffers(Handle);
            CloseHandle(Handle);
          end;
        end;
      until not FindNext(Found);
    finally
      FindClose(Found);
    end;
  end;
end;

function InPlace: Boolean;
begin
  Result := Replaced;
end;

// Which programs to close first, when it isn't Tether that runs this.
procedure RegisterExtraCloseApplicationsResources;
begin
  RegisterExtraCloseApplicationsResource(False, ExpandConstant('{app}\bin\tether.exe'));
end;

// Virus scanners hold new files for a moment, and so does a Tether that's quitting.
function Moved(From, Into: String): Boolean;
var
  Tries: Integer;
begin
  Result := RenameFile(From, Into);
  for Tries := 1 to 80 do
  begin
    if Result then
      exit;
    Sleep(250);
    Result := RenameFile(From, Into);
  end;
end;

function Part(Number: Integer): String;
begin
  case Number of
    0: Result := '\bin';
    1: Result := '\lib';
    2: Result := '\libexec';
    3: Result := '\share';
  else
    Result := '\etc';
  end;
end;

// The new Tether is all here: it changes places with the one that was.
function PutInPlace: Boolean;
var
  App: String;
  Number: Integer;
begin
  App := ExpandConstant('{app}');
  Result := ForceDirectories(App + '\old');
  Number := 0;
  while Result and (Number < 5) do
  begin
    if DirExists(App + Part(Number)) then
      Result := Moved(App + Part(Number), App + '\old' + Part(Number));
    if Result and DirExists(App + '\new' + Part(Number)) then
    begin
      Result := Moved(App + '\new' + Part(Number), App + Part(Number));
      if not Result then
        Moved(App + '\old' + Part(Number), App + Part(Number));
    end;
    if Result then
      Number := Number + 1;
  end;
  // As it was, then.
  if not Result then
    while Number > 0 do
    begin
      Number := Number - 1;
      Moved(App + Part(Number), App + '\new' + Part(Number));
      Moved(App + '\old' + Part(Number), App + Part(Number));
    end;
  DelTree(App + '\old', True, True, True);
  DelTree(App + '\new', True, True, True);
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  New, Ready: String;
  Tries, Code: Integer;
begin
  if CurStep = ssInstall then
  begin
    Began := True;
    // If the computer goes off now, it's finished at the next login.
    RegWriteStringValue(HKCU, Again, 'Tether', '"' + ExpandConstant('{srcexe}') +
      '" /VERYSILENT /SP- /SUPPRESSMSGBOXES /NORESTART /start=--background');
  end
  else if CurStep = ssPostInstall then
  begin
    New := ExpandConstant('{app}\new');
    WriteDown(New + '\bin');
    WriteDown(New + '\lib');
    WriteDown(New + '\share\glib-2.0');
    // Does it run on this computer at all?
    if Exec(New + '\bin\tether.exe', '--version', '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0) then
    begin
      // The Tether that's updating itself waits for this, to quit now.
      Ready := ExpandConstant('{param:ready}');
      if Ready <> '' then
        SaveStringToFile(Ready, '', False);
      Tries := 0;
      while CheckForMutexes(Running) and (Tries < 120) do
      begin
        Sleep(250);
        Tries := Tries + 1;
      end;
      Replaced := (not CheckForMutexes(Running)) and PutInPlace;
    end;
    if not Replaced then
    begin
      DelTree(New, True, True, True);
      if not WizardSilent then
        MsgBox('Tether couldn''t be updated. Quit it (also from the icon near the clock), then run this again.', mbError, MB_OK);
    end;
  end;
end;

function GetCustomSetupExitCode: Integer;
begin
  if Replaced then
    Result := 0
  else
    Result := 1;
end;

// However it went, there's a Tether, and it runs again.
procedure DeinitializeSetup;
var
  Tether: String;
  Code: Integer;
begin
  if not Began then
    exit;
  RegDeleteValue(HKCU, Again, 'Tether');
  Tether := ExpandConstant('{app}\bin\tether.exe');
  if WizardSilent and FileExists(Tether) and not CheckForMutexes(Running) then
    Exec(Tether, ExpandConstant('{param:start}'), '', SW_SHOWNORMAL, ewNoWait, Code);
end;
