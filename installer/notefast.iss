; Installeur de Notefast++ (Inno Setup 6), pour l'utilisateur courant : pas de droits
; administrateur, et le dossier reste modifiable par la mise à jour intégrée à l'éditeur.
; Compilation : ISCC /DAppVersion=0.19.0 installer\notefast.iss  -> dist\notefast-setup.exe

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{6E2B8E3C-4F57-4C1E-9B7A-2F4E5D8A9C31}
AppName=Notefast++
AppVersion={#AppVersion}
AppVerName=Notefast++ {#AppVersion}
AppPublisher=Alexis (acotinier)
AppPublisherURL=https://github.com/acotinier/notefast-plus-plus
AppCopyright=© 2026 Alexis (acotinier). MIT License.
VersionInfoVersion={#AppVersion}
VersionInfoCompany=Alexis (acotinier)
VersionInfoDescription=Notefast++ Setup
VersionInfoProductName=Notefast++
AppSupportURL=https://github.com/acotinier/notefast-plus-plus/issues
DefaultDirName={localappdata}\Programs\Notefast++
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
OutputDir=..\dist
OutputBaseFilename=notefast-setup
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\notefast.exe
UninstallDisplayName=Notefast++
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Un Notefast++ ouvert est fermé proprement (session gardée), puis relancé.
CloseApplications=yes
RestartApplications=yes
LicenseFile=..\LICENSE

[Languages]
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
fr.ContextMenu=« Modifier avec Notefast++ » dans le clic droit de l'Explorateur
en.ContextMenu="Edit with Notefast++" in the Explorer right-click menu
fr.OpenWith=Proposer Notefast++ dans « Ouvrir avec » (texte et code)
en.OpenWith=Offer Notefast++ in "Open with" (text and code)
fr.Integration=Intégration à Windows :
en.Integration=Windows integration:

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "contextmenu"; Description: "{cm:ContextMenu}"; GroupDescription: "{cm:Integration}"
Name: "openwith"; Description: "{cm:OpenWith}"; GroupDescription: "{cm:Integration}"

[Files]
Source: "..\target\release\notefast.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"
Source: "..\assets\third-party.txt"; DestDir: "{app}"; DestName: "THIRD-PARTY-NOTICES.txt"

[Icons]
Name: "{autoprograms}\Notefast++"; Filename: "{app}\notefast.exe"
Name: "{autodesktop}\Notefast++"; Filename: "{app}\notefast.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\notefast.exe"; Parameters: "--register menu"; Flags: runhidden; Tasks: contextmenu and not openwith
Filename: "{app}\notefast.exe"; Parameters: "--register openwith"; Flags: runhidden; Tasks: openwith and not contextmenu
Filename: "{app}\notefast.exe"; Parameters: "--register menu,openwith"; Flags: runhidden; Tasks: contextmenu and openwith
Filename: "{app}\notefast.exe"; Description: "{cm:LaunchProgram,Notefast++}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\notefast.exe"; Parameters: "--unregister"; Flags: runhidden; RunOnceId: "Unregister"

[UninstallDelete]
; Ancien exe laissé par une mise à jour intégrée.
Type: files; Name: "{app}\notefast.old"
Type: files; Name: "{app}\notefast.new"
