; Makes Flow-Setup.exe: iscc /DVersion=1.2.3 installer\flow.iss
; For one person and without an administrator, so that Flow may go on replacing itself.
#ifndef Version
  #error Say which version with /DVersion=
#endif

[Setup]
AppId={{7C1B0E5A-3F5D-4F0B-9E0B-F10E8C1A2D27}
AppName=Flow
AppVersion={#Version}
AppVerName=Flow
AppPublisher=LordxHobo
AppPublisherURL=https://github.com/LordxHobo/Flow
VersionInfoVersion={#Version}
DefaultDirName={localappdata}\Programs\Flow
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.18362
OutputDir=..\target\installer
OutputBaseFilename=Flow-Setup
SetupIconFile=..\crates\app\assets\flow.ico
UninstallDisplayIcon={app}\Flow.exe
UninstallDisplayName=Flow
Compression=lzma2/max
SolidCompression=yes
CloseApplications=yes
RestartApplications=no
ChangesAssociations=yes
#if Ver >= 0x06060000
WizardStyle=modern dark
WizardSmallImageFile=flow-58.png,flow-87.png,flow-116.png
WizardImageFile=side-164.png,side-246.png,side-328.png
#else
WizardStyle=modern
#endif

[Messages]
ButtonNext=&Install
WizardSelectTasks=Install Flow
SelectTasksDesc=Only for you, and without an administrator.
SelectTasksLabel2=What would you like to add?
FinishedHeadingLabel=Flow is installed
FinishedLabel=You can find it in the Start menu. From now on it keeps itself up to date.
FinishedLabelNoIcons=From now on it keeps itself up to date.
ClickFinish=

[Tasks]
Name: "explorer"; Description: "Add ""Open in Flow"" to the right-click menu of folders in Explorer"
Name: "desktop"; Description: "Put a shortcut on the desktop"; Flags: unchecked

[Files]
Source: "..\target\release\Flow.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Flow"; Filename: "{app}\Flow.exe"
Name: "{autodesktop}\Flow"; Filename: "{app}\Flow.exe"; Tasks: desktop

[Registry]
; A folder, the empty space in a folder, and a drive.
Root: HKCU; Subkey: "Software\Classes\Directory\shell\Flow"; ValueType: string; ValueData: "Open in Flow"; Flags: uninsdeletekey; Tasks: explorer
Root: HKCU; Subkey: "Software\Classes\Directory\shell\Flow"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\Flow.exe"; Tasks: explorer
Root: HKCU; Subkey: "Software\Classes\Directory\shell\Flow\command"; ValueType: string; ValueData: """{app}\Flow.exe"" ""%1"""; Tasks: explorer
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\Flow"; ValueType: string; ValueData: "Open in Flow"; Flags: uninsdeletekey; Tasks: explorer
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\Flow"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\Flow.exe"; Tasks: explorer
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\Flow\command"; ValueType: string; ValueData: """{app}\Flow.exe"" ""%V"""; Tasks: explorer
Root: HKCU; Subkey: "Software\Classes\Drive\shell\Flow"; ValueType: string; ValueData: "Open in Flow"; Flags: uninsdeletekey; Tasks: explorer
Root: HKCU; Subkey: "Software\Classes\Drive\shell\Flow"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\Flow.exe"; Tasks: explorer
Root: HKCU; Subkey: "Software\Classes\Drive\shell\Flow\command"; ValueType: string; ValueData: """{app}\Flow.exe"" ""%1"""; Tasks: explorer

[Run]
Filename: "{app}\Flow.exe"; Description: "Open Flow"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; What an update may have left.
Type: files; Name: "{app}\Flow.exe.new"
Type: files; Name: "{app}\Flow.exe.old"
Type: filesandordirs; Name: "{userappdata}\Flow\update"

[Code]
procedure CurStepChanged(Step: TSetupStep);
begin
  { Installed again, this time without it. }
  if (Step = ssInstall) and not WizardIsTaskSelected('explorer') then begin
    RegDeleteKeyIncludingSubkeys(HKCU, 'Software\Classes\Directory\shell\Flow');
    RegDeleteKeyIncludingSubkeys(HKCU, 'Software\Classes\Directory\Background\shell\Flow');
    RegDeleteKeyIncludingSubkeys(HKCU, 'Software\Classes\Drive\shell\Flow');
  end;
end;

function InitializeUninstall(): Boolean;
begin
  Result := True;
  while Result and CheckForMutexes('FlowExplorerInstalled') do
    Result := SuppressibleMsgBox('Flow is still open. Close it, then click OK.', mbInformation, MB_OKCANCEL, IDCANCEL) = IDOK;
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if (Step = usPostUninstall) and DirExists(ExpandConstant('{userappdata}\Flow')) then
    if SuppressibleMsgBox('Remove your settings too, such as pinned folders and open tabs?', mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
      DelTree(ExpandConstant('{userappdata}\Flow'), True, True, True);
end;
