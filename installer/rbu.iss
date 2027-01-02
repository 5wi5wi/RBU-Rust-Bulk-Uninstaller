#if VER != EncodeVer(6,7,1)
  #error Build with Inno Setup 6.7.1 using scripts/build-installer.ps1.
#endif
#ifndef AppVersion
  #error AppVersion is required.
#endif
#ifndef Arch
  #error Arch is required.
#endif
#ifndef SourceDir
  #error SourceDir is required.
#endif
#ifndef OutputDir
  #define OutputDir "..\dist"
#endif
#ifndef OutputBaseFilename
  #define OutputBaseFilename "rbu-setup"
#endif

[Setup]
AppId={{7E2A9C4B-3F6D-4A18-9B57-2D8E6F1C0A93}
AppName=RBU - Rust Bulk Uninstaller
AppVersion={#AppVersion}
VersionInfoVersion={#AppVersion}.0
AppPublisher=RBU contributors
AppPublisherURL=https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller
AppSupportURL=https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller
AppUpdatesURL=https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller
DefaultDirName={autopf}\RBU
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog commandline
MinVersion=10.0
OutputDir={#OutputDir}
OutputBaseFilename={#OutputBaseFilename}
SetupIconFile=..\assets\rbu.ico
UninstallDisplayIcon={app}\rbu-gui.exe
WizardStyle=modern
Compression=lzma2/ultra64
SolidCompression=yes
LZMAUseSeparateProcess=yes
ChangesEnvironment=yes
; Triggers SHChangeNotify(SHCNE_ASSOCCHANGED) on install/upgrade so Explorer
; refreshes cached shortcut icons for replaced binaries. RBU registers no file
; associations.
ChangesAssociations=yes
CloseApplications=yes
UsePreviousTasks=yes
#ifdef SignTool
SignTool=rbu
SignedUninstaller=yes
#endif

#if Arch == "arm64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#else
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#endif

[Files]
Source: "{#SourceDir}\rbu-gui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\rbu.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE-MIT"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion

[Tasks]
Name: "startmenuicon"; Description: "Create a &Start Menu shortcut"; GroupDescription: "Shortcuts:"
Name: "desktopicon"; Description: "Create a &Desktop shortcut"; GroupDescription: "Shortcuts:"; Flags: unchecked
Name: "addtopath"; Description: "Add the rbu CLI to &PATH"; GroupDescription: "Command line:"

[Icons]
Name: "{autoprograms}\RBU - Rust Bulk Uninstaller"; Filename: "{app}\rbu-gui.exe"; Tasks: startmenuicon
Name: "{autodesktop}\RBU - Rust Bulk Uninstaller"; Filename: "{app}\rbu-gui.exe"; Check: ShouldCreateDesktopIcon

[Run]
Filename: "{app}\rbu-gui.exe"; Description: "Launch RBU"; Flags: nowait postinstall skipifsilent runasoriginaluser; Check: not ShouldRelaunchGui
Filename: "{app}\rbu-gui.exe"; Description: "Launch RBU"; Flags: nowait runasoriginaluser; Check: ShouldRelaunchGui

[UninstallDelete]
Type: dirifempty; Name: "{app}"

[Code]
const
  EnvironmentKeyHKCU = 'Environment';
  EnvironmentKeyHKLM = 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment';
  RbuRegistryKey = 'Software\RBU';
  OwnedPathValueName = 'OwnedPathEntry';
  SignatureCacheFile = 'sig-cache.v1';
  StorageCacheFile = 'storage-cache.json';
  CurrentSignatureCacheFile = 'sig-cache.v2';
  ReparsePointAttribute = $400;

var
  UpgradeInstallDir: String;
  UpgradeDetected: Boolean;
  PreviousDesktopTask: Boolean;

function NormalizePathEntry(const Entry: String): String;
var
  Value: String;
begin
  Value := Trim(Entry);
  if Length(Value) >= 2 then
    if (Value[1] = '"') and (Value[Length(Value)] = '"') then
      Value := Copy(Value, 2, Length(Value) - 2);
  Result := RemoveBackslashUnlessRoot(Value);
end;

function SamePathEntry(const A, B: String): Boolean;
begin
  Result := CompareText(NormalizePathEntry(A), NormalizePathEntry(B)) = 0;
end;

function RbuUninstallKey(): String;
var
  AppId: String;
begin
  AppId := '{#SetupSetting("AppId")}';
  if Copy(AppId, 1, 2) = '{{' then
    Delete(AppId, 1, 1);
  Result := 'Software\Microsoft\Windows\CurrentVersion\Uninstall\' + AppId + '_is1';
end;

function ReadPreviousInstall(const RootKey: Integer; const SubKey: String;
  var InstallDir, SelectedTasks: String; var HasTasks: Boolean): Boolean;
begin
  HasTasks := False;
  if not RegQueryStringValue(RootKey, SubKey, 'InstallLocation', InstallDir) then
    if not RegQueryStringValue(RootKey, SubKey, 'Inno Setup: App Path', InstallDir) then
    begin
      Result := False;
      Exit;
    end;
  Result := True;
  HasTasks := RegQueryStringValue(RootKey, SubKey,
    'Inno Setup: Selected Tasks', SelectedTasks);
end;

procedure RememberUpgradeState;
var
  SubKey, Dir, Tasks: String;
  HasTasks: Boolean;
begin
  UpgradeInstallDir := '';
  UpgradeDetected := False;
  PreviousDesktopTask := False;
  SubKey := RbuUninstallKey;
  if not ReadPreviousInstall(HKA, SubKey, Dir, Tasks, HasTasks) then
  begin
    if IsAdminInstallMode then
    begin
      if not ReadPreviousInstall(HKCU, SubKey, Dir, Tasks, HasTasks) then
        Exit;
    end
    else if not ReadPreviousInstall(HKLM, SubKey, Dir, Tasks, HasTasks) then
      Exit;
    // The other hive is a different install mode: use it only to detect an
    // existing install/directory, not to import its desktop-task history.
    HasTasks := False;
  end;
  UpgradeDetected := True;
  UpgradeInstallDir := NormalizePathEntry(Dir);
  if HasTasks then
    PreviousDesktopTask := Pos(',desktopicon,', ',' + LowerCase(Tasks) + ',') > 0;
end;

function ShouldRelaunchGui(): Boolean;
begin
  Result := ExpandConstant('{param:RELAUNCHGUI|0}') = '1';
end;

function ShouldCreateDesktopIcon(): Boolean;
var
  ShortcutPath: String;
  TaskSelected, DirChanged: Boolean;
begin
  Result := False;
  ShortcutPath := ExpandConstant('{autodesktop}\RBU - Rust Bulk Uninstaller.lnk');
  TaskSelected := WizardIsTaskSelected('desktopicon');
  if not UpgradeDetected then
  begin
    Result := TaskSelected;
    Exit;
  end;
  DirChanged := not SamePathEntry(ExpandConstant('{app}'), UpgradeInstallDir);
  if FileExists(ShortcutPath) then
  begin
    if DirChanged then
    begin
      Log('Retargeting existing desktop shortcut: ' + ShortcutPath);
      Result := True;
    end
    else
      Log('Preserving existing desktop shortcut: ' + ShortcutPath);
    Exit;
  end;
  if TaskSelected and not PreviousDesktopTask then
    Result := True;
end;

function InitializeSetup(): Boolean;
begin
  RememberUpgradeState;
  Result := True;
end;

function PathContains(const Value, Entry: String): Boolean;
var
  Rest, Item: String;
  Separator: Integer;
begin
  Result := False;
  Rest := Value;
  while True do
  begin
    Separator := Pos(';', Rest);
    if Separator > 0 then
    begin
      Item := Copy(Rest, 1, Separator - 1);
      Delete(Rest, 1, Separator);
    end
    else
    begin
      Item := Rest;
      Rest := '';
    end;

    if SamePathEntry(Item, Entry) then
    begin
      Result := True;
      Exit;
    end;

    if Separator = 0 then
      Break;
  end;
end;

function AddPathEntry(const Value, Entry: String): String;
var
  Rest, Item: String;
  Separator: Integer;
begin
  if PathContains(Value, Entry) then
  begin
    Result := Value;
    Exit;
  end;

  Result := '';
  Rest := Value;
  while True do
  begin
    Separator := Pos(';', Rest);
    if Separator > 0 then
    begin
      Item := Copy(Rest, 1, Separator - 1);
      Delete(Rest, 1, Separator);
    end
    else
    begin
      Item := Rest;
      Rest := '';
    end;
    if Item <> '' then
    begin
      if Result <> '' then
        Result := Result + ';';
      Result := Result + Item;
    end;
    if Separator = 0 then
      Break;
  end;
  if Result <> '' then
    Result := Result + ';';
  Result := Result + Entry;
end;

function RemovePathEntry(const Value, Entry: String): String;
var
  Rest, Item: String;
  Separator, Matches: Integer;
begin
  if Trim(Entry) = '' then
  begin
    Result := Value;
    Exit;
  end;

  Rest := Value;
  Matches := 0;
  while True do
  begin
    Separator := Pos(';', Rest);
    if Separator > 0 then
    begin
      Item := Copy(Rest, 1, Separator - 1);
      Delete(Rest, 1, Separator);
    end
    else
    begin
      Item := Rest;
      Rest := '';
    end;
    if SamePathEntry(Item, Entry) then
      Inc(Matches);
    if Separator = 0 then
      Break;
  end;

  if Matches <> 1 then
  begin
    if Matches > 1 then
      Log('Refusing to remove ambiguous PATH entry: ' + Entry);
    Result := Value;
    Exit;
  end;

  Rest := Value;
  Result := '';
  while True do
  begin
    Separator := Pos(';', Rest);
    if Separator > 0 then
    begin
      Item := Copy(Rest, 1, Separator - 1);
      Delete(Rest, 1, Separator);
    end
    else
    begin
      Item := Rest;
      Rest := '';
    end;

    if Item <> '' then
    begin
      if not SamePathEntry(Item, Entry) then
      begin
        if Result <> '' then
          Result := Result + ';';
        Result := Result + Item;
      end;
    end;

    if Separator = 0 then
      Break;
  end;
end;

function ReadOwnedPathEntry(const RootKey: Integer): String;
var
  Value: String;
begin
  Result := '';
  if RegQueryStringValue(RootKey, RbuRegistryKey, OwnedPathValueName, Value) then
    Result := Value;
end;

function WriteOwnedPathEntry(const RootKey: Integer; const Entry: String): Boolean;
begin
  if Entry = '' then
  begin
    if RegValueExists(RootKey, RbuRegistryKey, OwnedPathValueName) then
      Result := RegDeleteValue(RootKey, RbuRegistryKey, OwnedPathValueName)
    else
      Result := True;
    if Result then
      RegDeleteKeyIfEmpty(RootKey, RbuRegistryKey);
  end
  else
    Result := RegWriteStringValue(RootKey, RbuRegistryKey, OwnedPathValueName, Entry);
  if not Result then
    Log('Could not update PATH ownership under ' + RbuRegistryKey);
end;

function ReadPathValue(const RootKey: Integer; const SubKey: String; var Value: String;
  var Exists: Boolean): Boolean;
begin
  Result := True;
  Exists := RegQueryStringValue(RootKey, SubKey, 'Path', Value);
  if not Exists then
  begin
    Value := '';
    if RegValueExists(RootKey, SubKey, 'Path') then
    begin
      Log('Refusing to modify non-string PATH under ' + SubKey);
      Result := False;
    end;
  end;
end;

function WritePathValue(const RootKey: Integer; const SubKey, Value: String;
  const Existed: Boolean): Boolean;
begin
  if Value = '' then
  begin
    if (RootKey = HKCU) and Existed then
      Result := RegDeleteValue(HKCU, SubKey, 'Path')
    else if Existed then
      Result := RegWriteStringValue(RootKey, SubKey, 'Path', '')
    else
      Result := True;
  end
  else if Existed then
    // RegWriteStringValue keeps an existing REG_EXPAND_SZ value's type.
    Result := RegWriteStringValue(RootKey, SubKey, 'Path', Value)
  else
    Result := RegWriteExpandStringValue(RootKey, SubKey, 'Path', Value);
  if not Result then
    Log('Could not update PATH under ' + SubKey);
end;

function RestorePathValue(const RootKey: Integer; const SubKey, Value: String;
  const Existed: Boolean): Boolean;
begin
  if Existed then
    Result := RegWriteStringValue(RootKey, SubKey, 'Path', Value)
  else if RegValueExists(RootKey, SubKey, 'Path') then
    Result := RegDeleteValue(RootKey, SubKey, 'Path')
  else
    Result := True;
end;

procedure ReconcilePath(const RootKey: Integer; const SubKey: String; const AddToPath: Boolean);
var
  Entry, OwnedEntry, NewOwnedEntry, Value, NewValue: String;
  Existed: Boolean;
begin
  if not ReadPathValue(RootKey, SubKey, Value, Existed) then
    Exit;

  Entry := ExpandConstant('{app}');
  OwnedEntry := ReadOwnedPathEntry(RootKey);
  // Never claim or remove another installation's PATH entry.
  if (OwnedEntry <> '') and (not SamePathEntry(OwnedEntry, Entry)) then
  begin
    Log('Leaving another RBU installation PATH entry intact');
    Exit;
  end;
  NewValue := Value;
  NewOwnedEntry := OwnedEntry;

  if not AddToPath then
  begin
    if Trim(OwnedEntry) = '' then
    begin
      if RegValueExists(RootKey, RbuRegistryKey, OwnedPathValueName) then
        WriteOwnedPathEntry(RootKey, '');
      Exit;
    end;
    NewOwnedEntry := '';
    if PathContains(NewValue, OwnedEntry) then
      NewValue := RemovePathEntry(NewValue, OwnedEntry);
  end
  else
  begin
    if Trim(OwnedEntry) = '' then
    begin
      NewOwnedEntry := '';
    end;

    if not PathContains(NewValue, Entry) then
    begin
      NewValue := AddPathEntry(NewValue, Entry);
      NewOwnedEntry := Entry;
    end
    else if Trim(OwnedEntry) = '' then
      NewOwnedEntry := '';
  end;

  if NewOwnedEntry = '' then
  begin
    if OwnedEntry <> '' then
    begin
      // Drop ownership before touching PATH so a failed write cannot leave a
      // stale marker that later removes a user re-adding the same path.
      if not WriteOwnedPathEntry(RootKey, '') then
        Exit;
      if NewValue <> Value then
        if not WritePathValue(RootKey, SubKey, NewValue, Existed) then
        begin
          WriteOwnedPathEntry(RootKey, OwnedEntry);
          Exit;
        end;
    end
    else if RegValueExists(RootKey, RbuRegistryKey, OwnedPathValueName) then
      WriteOwnedPathEntry(RootKey, '');
  end
  else
  begin
    if NewValue <> Value then
      if not WritePathValue(RootKey, SubKey, NewValue, Existed) then
        Exit;
    if NewOwnedEntry <> OwnedEntry then
      if not WriteOwnedPathEntry(RootKey, NewOwnedEntry) then
      begin
        if NewValue <> Value then
          RestorePathValue(RootKey, SubKey, Value, Existed);
      end;
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep <> ssPostInstall then
    Exit;

  if IsAdminInstallMode then
    ReconcilePath(HKLM, EnvironmentKeyHKLM, WizardIsTaskSelected('addtopath'))
  else
    ReconcilePath(HKCU, EnvironmentKeyHKCU, WizardIsTaskSelected('addtopath'));
end;

function RbuLocalRoot: String;
begin
  Result := AddBackslash(ExpandConstant('{localappdata}')) + 'rbu';
end;

function RbuRoamingRoot: String;
begin
  Result := AddBackslash(ExpandConstant('{userappdata}')) + 'rbu';
end;

function IsReparsePoint(const Path: String): Boolean;
var
  FindRec: TFindRec;
begin
  Result := False;
  if not FindFirst(Path, FindRec) then
    Exit;
  try
    Result := (FindRec.Attributes and ReparsePointAttribute) <> 0;
  finally
    FindClose(FindRec);
  end;
end;

function SafeDeleteTree(const Path: String): Boolean;
var
  FindRec: TFindRec;
  EntryName, EntryPath: String;
  IsDirectory, IsReparse: Boolean;
begin
  Result := True;
  if not FindFirst(AddBackslash(Path) + '*', FindRec) then
  begin
    if DirExists(Path) then
      Result := RemoveDir(Path);
    Exit;
  end;
  try
    repeat
      EntryName := FindRec.Name;
      if (EntryName <> '.') and (EntryName <> '..') then
      begin
        EntryPath := AddBackslash(Path) + EntryName;
        IsDirectory := (FindRec.Attributes and FILE_ATTRIBUTE_DIRECTORY) <> 0;
        IsReparse := (FindRec.Attributes and ReparsePointAttribute) <> 0;
        if IsReparse then
        begin
          // Never descend through a symlink or junction. Removing the link
          // itself is safe and leaves its target untouched.
          if IsDirectory then
          begin
            if not RemoveDir(EntryPath) then
              Result := False;
          end
          else if not DeleteFile(EntryPath) then
            Result := False;
        end
        else if IsDirectory then
        begin
          if not SafeDeleteTree(EntryPath) then
            Result := False;
        end
        else if not DeleteFile(EntryPath) then
          Result := False;
      end;
    until not FindNext(FindRec);
  finally
    FindClose(FindRec);
  end;
  if DirExists(Path) and (not RemoveDir(Path)) then
    Result := False;
end;

procedure RemoveOwnedTree(const Path: String);
begin
  if not DirExists(Path) then
    Exit;
  if IsReparsePoint(Path) then
  begin
    Log('Refusing to traverse reparse point: ' + Path);
    Exit;
  end;
  if not SafeDeleteTree(Path) then
    Log('Could not remove all entries under: ' + Path);
end;

procedure RemoveEmptyOwnedDir(const Path: String);
begin
  if DirExists(Path) and (not IsReparsePoint(Path)) then
    RemoveDir(Path);
end;

function OtherInstall(const Root: Integer): Boolean;
var
  Dir, Tasks: String;
  HasTasks: Boolean;
begin
  Dir := ReadOwnedPathEntry(Root);
  Result := (Dir <> '') and (not SamePathEntry(Dir, ExpandConstant('{app}')));
  if Result then Exit;
  if ReadPreviousInstall(Root, RbuUninstallKey, Dir, Tasks, HasTasks) then
    Result := (Dir <> '') and (not SamePathEntry(Dir, ExpandConstant('{app}')));
end;

procedure CleanupExplorerContextMenu(var SharedData: Boolean);
var
  Verbs: array[0..2] of String;
  I: Integer;
  SubKey, CommandValue, ExpectedCommand: String;
begin
  Verbs[0] := 'Software\Classes\*\shell\RBUUninstall';
  Verbs[1] := 'Software\Classes\Directory\shell\RBUUninstall';
  Verbs[2] := 'Software\Classes\lnkfile\shell\RBUUninstall';
  ExpectedCommand := '"' + RemoveBackslashUnlessRoot(ExpandConstant('{app}')) + '\rbu-gui.exe" --target-path "%1"';
  for I := 0 to 2 do
  begin
    SubKey := Verbs[I];
    if RegQueryStringValue(HKCU, SubKey + '\command', '', CommandValue) then
    begin
      if CompareText(CommandValue, ExpectedCommand) = 0 then
        RegDeleteKeyIncludingSubkeys(HKCU, SubKey)
      else
        SharedData := True;
    end
    else if RegKeyExists(HKCU, SubKey) then
      SharedData := True;
  end;
end;

// Purge only local, unredirected paths below this user's profile.
function IsLocalProfileTree(Path: String): Boolean;
var
  Profile, Parent: String;
begin
  Result := False;
  Profile := RemoveBackslashUnlessRoot(GetEnv('USERPROFILE'));
  if (Length(Profile) < 3) or (Copy(Profile, 2, 2) <> ':\') then
    Exit;
  if CompareText(Copy(Path, 1, Length(Profile) + 1), AddBackslash(Profile)) <> 0 then
    Exit;
  while Length(Path) >= Length(Profile) do
  begin
    if IsReparsePoint(Path) then
      Exit;
    if CompareText(Path, Profile) = 0 then
    begin
      Result := True;
      Exit;
    end;
    Parent := ExtractFileDir(Path);
    if Parent = Path then
      Exit;
    Path := Parent;
  end;
end;

procedure RemoveOwnedFile(const Path: String);
begin
  if FileExists(Path) then
    if IsReparsePoint(Path) then
      Log('Skipped reparse point: ' + Path)
    else if not DeleteFile(Path) then
      Log('Incomplete cleanup, retained file: ' + Path);
end;

procedure CleanupRuntimeLeftovers;
var
  LocalRoot, RoamingRoot: String;
begin
  LocalRoot := RbuLocalRoot;
  RoamingRoot := RbuRoamingRoot;
  if IsReparsePoint(LocalRoot) then
    Log('Refusing to clean a reparse-point Local AppData root: ' + LocalRoot)
  else
  begin
    // Only the updater can establish whether a staging lease is abandoned.
    RemoveOwnedFile(LocalRoot + '\' + CurrentSignatureCacheFile);
    RemoveOwnedFile(LocalRoot + '\' + SignatureCacheFile);
    RemoveOwnedFile(LocalRoot + '\' + StorageCacheFile);
    RemoveOwnedFile(LocalRoot + '\' + StorageCacheFile + '.tmp');
  end;
  if IsReparsePoint(RoamingRoot) then
    Log('Refusing to clean a reparse-point Roaming AppData root: ' + RoamingRoot)
  else
  begin
    RemoveOwnedFile(RoamingRoot + '\gui-state.json.tmp');
    RemoveOwnedFile(RoamingRoot + '\uninstall-history.json.tmp');
  end;
end;

function HasPurgeDataSwitch: Boolean;
var
  Index: Integer;
begin
  Result := CompareText(ExpandConstant('{param:PURGEDATA|0}'), '1') = 0;
  if Result then
    Exit;
  for Index := 1 to ParamCount do
    if CompareText(ParamStr(Index), '/PURGEDATA') = 0 then
    begin
      Result := True;
      Exit;
    end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  LocalRoot, RoamingRoot: String;
  PurgeData, SharedData: Boolean;
begin
  if CurUninstallStep <> usUninstall then
    Exit;

  if IsAdminInstallMode then
  begin
    ReconcilePath(HKLM, EnvironmentKeyHKLM, False);
    Log('Machine uninstall leaves per-user RBU data and shell settings intact; machine recovery data under ProgramData is not removed automatically');
    Exit;
  end;
  if IsAdmin then
  begin
    Log('Elevated uninstall skipped profile cleanup and user PATH changes; machine recovery data under ProgramData requires explicit quarantine purge --machine');
    Exit;
  end;
  ReconcilePath(HKCU, EnvironmentKeyHKCU, False);

  SharedData := OtherInstall(HKCU) or OtherInstall(HKLM);
  CleanupExplorerContextMenu(SharedData);
  if SharedData then
  begin
    Log('Preserving shared RBU settings, caches and backups');
    Exit;
  end;

  LocalRoot := RbuLocalRoot;
  RoamingRoot := RbuRoamingRoot;
  if (not IsLocalProfileTree(LocalRoot)) or (not IsLocalProfileTree(RoamingRoot)) then
  begin
    Log('Incomplete cleanup, retained redirected or unverified profile data');
    Exit;
  end;
  PurgeData := HasPurgeDataSwitch;
  if (not PurgeData) and (not UninstallSilent) then
  begin
    if MsgBox(
      'Also remove RBU saved user data?' + #13#10#13#10 +
      'This removes configuration, notes, tags, hidden and protected lists, ' +
      'uninstall history, logs, per-user quarantine batches, and .reg backups ' +
      'in this Windows profile. Machine recovery data under ' +
      '%ProgramData%\RBU-Recovery-v1 is not removed; delete selected batches ' +
      'with "rbu quarantine purge BATCH_ID --machine --yes" from an elevated session.' + #13#10#13#10 +
      'Choose No to keep this data for a future reinstall.',
      mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
      PurgeData := True;
  end;

  CleanupRuntimeLeftovers;
  // /PURGEDATA removes only this user's profile data. Machine recovery
  // batches stay until an elevated "rbu quarantine purge --machine --yes".
  if PurgeData then
  begin
    if not IsReparsePoint(RoamingRoot) then
    begin
      RemoveOwnedFile(RoamingRoot + '\gui-state.json');
      RemoveOwnedFile(RoamingRoot + '\uninstall-history.json');
      RemoveOwnedTree(RoamingRoot + '\logs');
    end;
    if not IsReparsePoint(LocalRoot) then
    begin
      RemoveOwnedTree(LocalRoot + '\backups');
      RemoveOwnedTree(LocalRoot + '\startup-backups');
      RemoveOwnedTree(LocalRoot + '\quarantine');
      RemoveOwnedTree(LocalRoot + '\logs');
    end;
  end;
  RemoveEmptyOwnedDir(RoamingRoot);
  RemoveEmptyOwnedDir(LocalRoot);
end;
