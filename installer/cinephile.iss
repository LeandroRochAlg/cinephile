[Setup]
AppId={{6D9B4A7D-DA92-43FD-B84C-141DD9351256}
AppName=Cinephile
AppVersion={#CinephileVersion}
AppPublisher=Cinephile
AppPublisherURL=https://github.com/LeandroRochAlg/cinephile
DefaultDirName={localappdata}\Programs\Cinephile
DefaultGroupName=Cinephile
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
CloseApplications=yes
RestartApplications=no
SetupIconFile=cinephile.ico
UninstallDisplayIcon={app}\cinephile.ico
VersionInfoVersion={#CinephileVersion}
OutputBaseFilename=cinephile-windows-x86_64-setup
WizardStyle=modern
Compression=lzma2

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "brazilianportuguese"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Files]
Source: "{#CinephileBinary}"; DestDir: "{app}"; DestName: "cinephile.exe"; Flags: ignoreversion
Source: "cinephile.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\web\icons-LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
#ifdef WebViewLoader
Source: "{#WebViewLoader}"; DestDir: "{app}"; Flags: ignoreversion
#endif

[Icons]
Name: "{userprograms}\Cinephile"; Filename: "{app}\cinephile.exe"; WorkingDir: "{app}"; IconFilename: "{app}\cinephile.ico"

[Run]
Filename: "{app}\cinephile.exe"; Description: "{cm:LaunchProgram,Cinephile}"; Flags: nowait postinstall skipifsilent
