#if VER < EncodeVer(6,3,0)
  #error Inno Setup 6.3 or newer is required to compile this script.
#endif

; RBU - Rust Bulk Uninstaller
; Build with scripts/build-installer.ps1, or pass the defines to ISCC directly.

#ifndef AppVersion
  #define AppVersion "0.5.6"
#endif
#ifndef Arch
  #define Arch "x64"
#endif
#ifndef SourceDir
  #define SourceDir "..\target\release"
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
AppPublisher=RBU contributors
AppPublisherURL=https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller
AppSupportURL=https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller
AppUpdatesURL=https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller
DefaultDirName={autopf}\RBU
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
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
Name: "{autodesktop}\RBU - Rust Bulk Uninstaller"; Filename: "{app}\rbu-gui.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\rbu-gui.exe"; Description: "Launch RBU"; Flags: nowait postinstall skipifsilent

[Code]
const
  EnvironmentKeyHKCU = 'Environment';
  EnvironmentKeyHKLM = 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment';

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
begin
  if PathContains(Value, Entry) then
    Result := Value
  else if Value = '' then
    Result := Entry
  else if Value[Length(Value)] = ';' then
    Result := Value + Entry
  else
    Result := Value + ';' + Entry;
end;

function RemovePathEntry(const Value, Entry: String): String;
var
  Rest, Item, Remaining: String;
  Separator: Integer;
  HasItem: Boolean;
begin
  Rest := Value;
  Remaining := '';
  HasItem := False;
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

    if not SamePathEntry(Item, Entry) then
    begin
      if HasItem then
        Remaining := Remaining + ';';
      Remaining := Remaining + Item;
      HasItem := True;
    end;

    if Separator = 0 then
      Break;
  end;
  Result := Remaining;
end;

procedure UpdatePath(const RootKey: Integer; const SubKey: String; const Entry: String; const Add: Boolean);
var
  Value, NewValue: String;
begin
  if not RegQueryStringValue(RootKey, SubKey, 'Path', Value) then
    Value := '';

  if Add then
    NewValue := AddPathEntry(Value, Entry)
  else
    NewValue := RemovePathEntry(Value, Entry);

  if NewValue = Value then
    Exit;

  if NewValue = '' then
  begin
    if RootKey = HKCU then
      RegDeleteValue(HKCU, SubKey, 'Path')
    else if not RegWriteExpandStringValue(HKLM, SubKey, 'Path', '') then
      Log('Could not clear PATH under ' + SubKey);
    Exit;
  end;

  if not RegWriteExpandStringValue(RootKey, SubKey, 'Path', NewValue) then
    Log('Could not update PATH under ' + SubKey);
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Entry: String;
begin
  if CurStep <> ssPostInstall then
    Exit;

  Entry := ExpandConstant('{app}');
  if WizardIsTaskSelected('addtopath') then
  begin
    if IsAdminInstallMode then
    begin
      UpdatePath(HKLM, EnvironmentKeyHKLM, Entry, True);
      UpdatePath(HKCU, EnvironmentKeyHKCU, Entry, False);
    end
    else
    begin
      UpdatePath(HKCU, EnvironmentKeyHKCU, Entry, True);
      UpdatePath(HKLM, EnvironmentKeyHKLM, Entry, False);
    end;
  end
  else
  begin
    UpdatePath(HKCU, EnvironmentKeyHKCU, Entry, False);
    UpdatePath(HKLM, EnvironmentKeyHKLM, Entry, False);
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Entry: String;
begin
  if CurUninstallStep <> usUninstall then
    Exit;

  Entry := ExpandConstant('{app}');
  UpdatePath(HKCU, EnvironmentKeyHKCU, Entry, False);
  UpdatePath(HKLM, EnvironmentKeyHKLM, Entry, False);
end;
