; Opal Presenter's Windows installer (Inno Setup 6).
;
; `cargo xtask dist` compiles this with ISCC and passes:
;   AppVersion  the version, as in Cargo.toml (0.1.0 or 0.1.0-alpha.1)
;   NumericVersion  its numbers only (0.1.0), for the file's version
;   SourceDir   the staged program folder (bin, lib, libexec, …)
;   OutputDir   where Setup is written
;   OutputBase  Setup's file name, without .exe
;
; It installs for the current user by default, into
; %LOCALAPPDATA%\Programs\Opal Presenter, so it needs no administrator
; rights: church computers are often locked down. People with those rights
; can choose to install for everyone instead.

#ifndef AppVersion
  #error AppVersion must be defined
#endif

[Setup]
; Never change AppId: Windows uses it to find an earlier install to upgrade.
AppId={{350DA4EA-7053-40D5-BCFE-F71AEDA0A09D}
AppName=Opal Presenter
AppVersion={#AppVersion}
AppVerName=Opal Presenter {#AppVersion}
VersionInfoVersion={#NumericVersion}
AppPublisher=TBC Productions
AppPublisherURL=https://github.com/tbc-productions/opal-presenter
AppSupportURL=https://github.com/tbc-productions/opal-presenter/issues
AppUpdatesURL=https://github.com/tbc-productions/opal-presenter/releases
DefaultDirName={autopf}\Opal Presenter
DefaultGroupName=Opal Presenter
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog commandline
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
LicenseFile={#SourceDir}\licences\LICENSE.txt
SetupIconFile={#SourceDir}\opal-presenter.ico
UninstallDisplayIcon={app}\opal-presenter.ico
UninstallDisplayName=Opal Presenter
; Follow Windows' light or dark mode ("dynamic", Inno Setup 6.6 and later).
; "windows11" gives the light pages the same flat controls the dark ones
; get, so the two read as one design rather than a classic dialog and a
; modern one.
WizardStyle=modern dynamic windows11
; Opal's artwork beside the Welcome and Finish pages, and its icon at the
; top of the others. make-wizard-images.py draws them at exactly the sizes
; Inno Setup 6.6+ uses at 100% to 250% display scaling, so Setup picks an
; exact fit instead of stretching one image. Setup reads PNG, with
; transparency, since 6.6.
WizardImageFile=wizard-image-202x386.png,wizard-image-269x515.png,wizard-image-336x643.png,wizard-image-403x772.png,wizard-image-430x824.png,wizard-image-498x953.png,wizard-image-534x1022.png
; The bright panel glares beside a dark page, so dark mode gets a deeper one.
WizardImageFileDynamicDark=wizard-image-dark-202x386.png,wizard-image-dark-269x515.png,wizard-image-dark-336x643.png,wizard-image-dark-403x772.png,wizard-image-dark-430x824.png,wizard-image-dark-498x953.png,wizard-image-dark-534x1022.png
; The icon's tile reads well on light and dark pages alike, so one set
; serves both. It is named twice because, in dynamic dark mode, Setup shows
; its own built-in image unless the DynamicDark directive names one. "none"
; keeps the icon's rounded corners transparent rather than filling them
; with a colour that may not match the page.
WizardSmallImageFile=wizard-small-58.png,wizard-small-77.png,wizard-small-97.png,wizard-small-116.png,wizard-small-124.png,wizard-small-143.png,wizard-small-159.png
WizardSmallImageFileDynamicDark=wizard-small-58.png,wizard-small-77.png,wizard-small-97.png,wizard-small-116.png,wizard-small-124.png,wizard-small-143.png,wizard-small-159.png
WizardSmallImageBackColor=none
WizardSmallImageBackColorDynamicDark=none
; Updating an existing install. Setup finds it by AppId, in either install
; mode, and these (Inno Setup's defaults, spelt out because Opal relies on
; them) reuse what the person chose last time:
;   UsePreviousPrivileges  the same install mode, for this user or for
;                          everyone, without asking again
;   UsePreviousAppDir      the same folder
;   UsePreviousTasks       the same tasks, such as the desktop shortcut
;   UsePreviousLanguage    the same language
;   DisableDirPage=auto    no folder page when updating
; The Welcome page is turned on so an update can say what it will do; the
; [Code] section below skips it on a new install, and skips the licence,
; tasks and Ready pages on an update.
UsePreviousPrivileges=yes
UsePreviousAppDir=yes
UsePreviousTasks=yes
UsePreviousLanguage=yes
DisableDirPage=auto
DisableWelcomePage=no
Compression=lzma2/max
SolidCompression=yes
OutputDir={#OutputDir}
OutputBaseFilename={#OutputBase}
; Opal may be running when an update is installed over it.
CloseApplications=yes
; Tells Explorer the file types below changed.
ChangesAssociations=yes
RestartApplications=no

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[InstallDelete]
; An update replaces GStreamer's plugins whole, so none are left behind
; from an older version.
Type: filesandordirs; Name: "{app}\lib"
Type: filesandordirs; Name: "{app}\libexec"

; Opal's own files open in Opal: services, packs and library items. Under
; HKA (the current user's classes, or the machine's when installing for
; everyone); removed again on uninstall. "%1" is the file; a second launch
; hands it to the Opal already running.
[Registry]
Root: HKA; Subkey: "Software\Classes\.opal-service"; ValueType: string; ValueName: ""; ValueData: "OpalPresenter.Service"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.opal-service\OpenWithProgids"; ValueType: string; ValueName: "OpalPresenter.Service"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\OpalPresenter.Service"; ValueType: string; ValueName: ""; ValueData: "Opal service"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\OpalPresenter.Service\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\opal-presenter.ico"
Root: HKA; Subkey: "Software\Classes\OpalPresenter.Service\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\bin\opal-presenter.exe"" ""%1"""
Root: HKA; Subkey: "Software\Classes\.opal-pack"; ValueType: string; ValueName: ""; ValueData: "OpalPresenter.Pack"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.opal-pack\OpenWithProgids"; ValueType: string; ValueName: "OpalPresenter.Pack"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\OpalPresenter.Pack"; ValueType: string; ValueName: ""; ValueData: "Opal pack"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\OpalPresenter.Pack\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\opal-presenter.ico"
Root: HKA; Subkey: "Software\Classes\OpalPresenter.Pack\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\bin\opal-presenter.exe"" ""%1"""
Root: HKA; Subkey: "Software\Classes\.opal"; ValueType: string; ValueName: ""; ValueData: "OpalPresenter.Item"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.opal\OpenWithProgids"; ValueType: string; ValueName: "OpalPresenter.Item"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\OpalPresenter.Item"; ValueType: string; ValueName: ""; ValueData: "Opal library item"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\OpalPresenter.Item\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\opal-presenter.ico"
Root: HKA; Subkey: "Software\Classes\OpalPresenter.Item\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\bin\opal-presenter.exe"" ""%1"""

[Icons]
Name: "{autoprograms}\Opal Presenter"; Filename: "{app}\bin\opal-presenter.exe"; IconFilename: "{app}\opal-presenter.ico"
Name: "{autodesktop}\Opal Presenter"; Filename: "{app}\bin\opal-presenter.exe"; IconFilename: "{app}\opal-presenter.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\bin\opal-presenter.exe"; Description: "{cm:LaunchProgram,Opal Presenter}"; Flags: nowait postinstall skipifsilent

[CustomMessages]
UpdateTitle=Update Opal Presenter
UpdateText=Setup will update Opal Presenter from version %1 to version %2. It keeps the folder and choices from last time, and your library and settings stay as they are.%n%nClick Install to update, or Cancel to leave Opal Presenter as it is.
ReinstallTitle=Reinstall Opal Presenter
ReinstallText=Opal Presenter %1 is already installed. Setup will install it again, in the same folder and with the same choices as last time. Your library and settings stay as they are.%n%nClick Install to continue, or Cancel to leave Opal Presenter as it is.

[Code]
var
  { The version already installed, or '' on a new install. }
  PreviousVersion: String;

{ Setup's uninstall key for Opal. AppId is written with a doubled opening
  brace in [Setup], where the first escapes the second; the key has one. }
function UninstallKey: String;
begin
  Result := '{#SetupSetting("AppId")}';
  StringChangeEx(Result, '{{', '{', True);
  Result := 'Software\Microsoft\Windows\CurrentVersion\Uninstall\' + Result + '_is1';
end;

function IsUpdate: Boolean;
begin
  Result := PreviousVersion <> '';
end;

function InitializeSetup: Boolean;
begin
  { By now Setup has chosen the install mode, the earlier install's if there
    is one (UsePreviousPrivileges), so HKA is the root that install was
    registered under: the current user's, or the machine's. }
  if not RegQueryStringValue(HKA, UninstallKey, 'DisplayVersion', PreviousVersion) then
    PreviousVersion := '';
  if IsUpdate then
    Log('Opal Presenter ' + PreviousVersion + ' is installed; updating it.');
  Result := True;
end;

{ Inno Setup's check lists (the tasks list, and the Finish page's "Launch"
  box) size the gap for each box from Windows' unscaled 13-pixel check box
  bitmap, then draw the theme's box, which grows with the display scaling,
  right-aligned in that gap. Above about 125% the box is wider than the gap,
  and the list's left edge cuts it off: at 200% or 300% only a thin sliver
  shows. Widening the space beside the box (Offset) by as much as the box
  has grown makes room for all of it. }
procedure MakeRoomForCheckBoxes(List: TNewCheckListBox);
var
  Growth: Integer;
begin
  Growth := ScaleX(13) - 13;
  if Growth > 0 then
    List.Offset := List.Offset + Growth;
end;

procedure InitializeWizard;
begin
  MakeRoomForCheckBoxes(WizardForm.TasksList);
  MakeRoomForCheckBoxes(WizardForm.RunList);
  if IsUpdate then begin
    if PreviousVersion = '{#AppVersion}' then begin
      WizardForm.WelcomeLabel1.Caption := CustomMessage('ReinstallTitle');
      WizardForm.WelcomeLabel2.Caption := FmtMessage(CustomMessage('ReinstallText'), [PreviousVersion]);
    end else begin
      WizardForm.WelcomeLabel1.Caption := CustomMessage('UpdateTitle');
      WizardForm.WelcomeLabel2.Caption := FmtMessage(CustomMessage('UpdateText'), [PreviousVersion, '{#AppVersion}']);
    end;
    { The title is shorter than the stock one: close the gap it leaves. }
    WizardForm.AdjustLabelHeight(WizardForm.WelcomeLabel1);
    WizardForm.WelcomeLabel2.Top := WizardForm.WelcomeLabel1.Top + WizardForm.WelcomeLabel1.Height + ScaleY(16);
  end;
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  if IsUpdate then
    { Asked and answered last time: the licence, the tasks (reused by
      UsePreviousTasks) and the summary on the Ready page. The Welcome
      page says what will happen instead. }
    Result := (PageID = wpLicense) or (PageID = wpSelectTasks) or (PageID = wpReady)
  else
    { A new install starts at the licence, as it always has. }
    Result := PageID = wpWelcome;
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  { On an update the Welcome page is the last before installing, so its
    button says Install. }
  if IsUpdate and (CurPageID = wpWelcome) then
    WizardForm.NextButton.Caption := SetupMessage(msgButtonInstall);
end;
