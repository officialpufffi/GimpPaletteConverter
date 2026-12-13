#ifndef BuildVersion
  #error BuildVersion must be supplied by build-installer.ps1
#endif

#if Development == "true"
  #define AppName "GimpPaletteConverter (Development)"
  #define AppIdentity "officialpufffi.GimpPaletteConverter.Development"
  #define InstallFolder "GimpPaletteConverter-Dev"
  #define CliCommand "GimpPaletteConverter-cli-dev"
#else
  #define AppName "GimpPaletteConverter"
  #define AppIdentity "officialpufffi.GimpPaletteConverter"
  #define InstallFolder "GimpPaletteConverter"
  #define CliCommand "GimpPaletteConverter-cli"
#endif

[Setup]
AppId={#AppIdentity}
AppName={#AppName}
AppVersion={#BuildVersion}
AppPublisher=officialpufffi
AppPublisherURL=https://github.com/officialpufffi
AppSupportURL=https://github.com/officialpufffi/GimpPaletteConverter/issues
AppUpdatesURL=https://github.com/officialpufffi/GimpPaletteConverter/releases
DefaultDirName={localappdata}\Programs\{#InstallFolder}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir={#BinaryDirectory}
OutputBaseFilename=GimpPaletteConverter-v{#BuildVersion}-windows-x86_64-setup
SetupIconFile={#ProjectDirectory}\assets\app.ico
UninstallDisplayIcon={app}\GimpPaletteConverter.exe
VersionInfoVersion={#PackageVersion}.0
VersionInfoProductVersion={#PackageVersion}.0
VersionInfoProductTextVersion={#BuildVersion}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
ChangesEnvironment=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Files]
Source: "{#BinaryDirectory}\{#GuiName}"; DestDir: "{app}"; DestName: "GimpPaletteConverter.exe"; Flags: ignoreversion
Source: "{#BinaryDirectory}\{#CliName}"; DestDir: "{app}"; DestName: "GimpPaletteConverter-cli.exe"; Flags: ignoreversion
Source: "{#ProjectDirectory}\installer\cli.cmd"; DestDir: "{app}\bin"; DestName: "{#CliCommand}.cmd"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\{#AppName}"; Filename: "{app}\GimpPaletteConverter.exe"; WorkingDir: "{app}"

[Run]
Filename: "{app}\GimpPaletteConverter.exe"; Description: "Launch {#AppName}"; Flags: nowait postinstall skipifsilent

[Code]
const
  PathStateKey = 'Software\{#AppIdentity}';

function NormalizedPath(Value: String): String;
begin
  Value := RemoveQuotes(Trim(Value));
  while (Length(Value) > 3) and (Value[Length(Value)] = '\') do
    Delete(Value, Length(Value), 1);
  Result := Lowercase(Value);
end;

function ReadUserPath(): String;
begin
  Result := '';
  if RegValueExists(HKCU, 'Environment', 'Path') then
    if not RegQueryStringValue(HKCU, 'Environment', 'Path', Result) then
      RaiseException('Could not read the user PATH.');
end;

function HasPathEntry(const Value, Entry: String): Boolean;
var
  Remaining, Part: String;
  Separator: Integer;
begin
  Result := False;
  Remaining := Value;
  repeat
    Separator := Pos(';', Remaining);
    if Separator = 0 then begin
      Part := Remaining;
      Remaining := '';
    end else begin
      Part := Copy(Remaining, 1, Separator - 1);
      Delete(Remaining, 1, Separator);
    end;
    if NormalizedPath(Part) = NormalizedPath(Entry) then begin
      Result := True;
      Exit;
    end;
  until Separator = 0;
end;

procedure RemoveOwnedPath();
var
  Entry, Value, Remaining, Part, Updated: String;
  Separator: Integer;
  First: Boolean;
begin
  if not RegQueryStringValue(HKCU, PathStateKey, 'PathEntry', Entry) then
    Exit;
  Value := ReadUserPath();
  Remaining := Value;
  Updated := '';
  First := True;
  repeat
    Separator := Pos(';', Remaining);
    if Separator = 0 then begin
      Part := Remaining;
      Remaining := '';
    end else begin
      Part := Copy(Remaining, 1, Separator - 1);
      Delete(Remaining, 1, Separator);
    end;
    if NormalizedPath(Part) <> NormalizedPath(Entry) then begin
      if not First then
        Updated := Updated + ';';
      Updated := Updated + Part;
      First := False;
    end;
  until Separator = 0;
  if Updated <> Value then
    if not RegWriteExpandStringValue(HKCU, 'Environment', 'Path', Updated) then
      RaiseException('Could not remove the application directory from the user PATH.');
  RegDeleteValue(HKCU, PathStateKey, 'PathEntry');
  RegDeleteKeyIfEmpty(HKCU, PathStateKey);
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Entry, PreviousEntry, Value: String;
begin
  if CurStep <> ssPostInstall then
    Exit;
  Entry := ExpandConstant('{app}\bin');
  if RegQueryStringValue(HKCU, PathStateKey, 'PathEntry', PreviousEntry) then
    if NormalizedPath(PreviousEntry) <> NormalizedPath(Entry) then
      RemoveOwnedPath();
  Value := ReadUserPath();
  if HasPathEntry(Value, Entry) then
    Exit;
  if not RegWriteStringValue(HKCU, PathStateKey, 'PathEntry', Entry) then
    RaiseException('Could not save the PATH installation state.');
  if (Value <> '') and (Value[Length(Value)] <> ';') then
    Value := Value + ';';
  if not RegWriteExpandStringValue(HKCU, 'Environment', 'Path', Value + Entry) then begin
    RegDeleteValue(HKCU, PathStateKey, 'PathEntry');
    RaiseException('Could not add the CLI to the user PATH.');
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    RemoveOwnedPath();
end;
