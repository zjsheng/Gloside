; Build through package-windows.py, which generates the application file list.
[Setup]
AppId={{ED8DCBBF-982C-4193-8F25-2135A8874D42}
AppName=Gloside
AppVersion={#AppVersion}
AppPublisher=Gloside
VersionInfoVersion={#AppFileVersion}
VersionInfoTextVersion={#AppVersion}
VersionInfoDescription=Gloside Setup
VersionInfoProductName=Gloside
DefaultDirName={autopf}\Gloside
DefaultGroupName=Gloside
UninstallDisplayIcon={app}\gloside.exe
SetupIconFile=..\assets\gloside.ico
OutputBaseFilename=Gloside-{#AppVersion}-windows-x64-setup
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0.17763
PrivilegesRequired=lowest
WizardStyle=modern
DisableProgramGroupPage=yes
CloseApplications=yes
CloseApplicationsFilter=gloside*.exe
RestartApplications=no
Compression=lzma2
SolidCompression=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "zhcn"; MessagesFile: "..\THIRD_PARTY\inno-setup\ChineseSimplified.isl"

[CustomMessages]
english.RuntimeRequired=Install or repair the Microsoft Visual C++ v14 Redistributable for x64 (14.50.35719.0 or later), then retry Gloside setup.
zhcn.RuntimeRequired=请安装或修复 Microsoft Visual C++ v14 x64 运行库（14.50.35719.0 或更新版本），然后重试安装 Gloside。
english.RuntimeOpenPage=Open the official Microsoft download page?
zhcn.RuntimeOpenPage=打开微软官方下载页面吗？

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
#include FilesInclude

[Icons]
Name: "{group}\Gloside"; Filename: "{app}\gloside.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\Gloside"; Filename: "{app}\gloside.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\gloside.exe"; WorkingDir: "{app}"; Description: "{cm:LaunchProgram,Gloside}"; Flags: nowait postinstall skipifsilent runasoriginaluser

[Code]
const
  RuntimeKey = 'SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64';
  RuntimePage = 'https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist/';

function RuntimeVersionIsSupported(RootKey: Integer): Boolean;
var
  Installed, Major, Minor, Build: Cardinal;
begin
  Result := False;
  if not RegQueryDWordValue(RootKey, RuntimeKey, 'Installed', Installed) then
    Exit;
  if (Installed <> 1) or
    not RegQueryDWordValue(RootKey, RuntimeKey, 'Major', Major) or
    not RegQueryDWordValue(RootKey, RuntimeKey, 'Minor', Minor) or
    not RegQueryDWordValue(RootKey, RuntimeKey, 'Bld', Build) then
    Exit;

  { 14.50.35719.0 is the runtime verified with the x64 OCR and Q4 workers. }
  Result := (Major > 14) or
    ((Major = 14) and ((Minor > 50) or ((Minor = 50) and (Build >= 35719))));
end;

function RuntimeIsReady: Boolean;
begin
  Result := (RuntimeVersionIsSupported(HKLM64) or RuntimeVersionIsSupported(HKLM32)) and
    FileExists(ExpandConstant('{sys}\vcruntime140.dll')) and
    FileExists(ExpandConstant('{sys}\vcruntime140_1.dll')) and
    FileExists(ExpandConstant('{sys}\msvcp140.dll')) and
    FileExists(ExpandConstant('{sys}\msvcp140_1.dll'));
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ExitCode: Integer;
begin
  Result := '';
  if RuntimeIsReady then
  begin
    Log('Visual C++ x64 runtime meets the requirement.');
    Exit;
  end;
  Result := CustomMessage('RuntimeRequired') + #13#10 + RuntimePage;
  Log(Result);
  if not WizardSilent then
  begin
    if MsgBox(Result + #13#10#13#10 + CustomMessage('RuntimeOpenPage'),
      mbConfirmation, MB_YESNO) = IDYES then
    begin
      if not ShellExec('open', RuntimePage, '', '', SW_SHOWNORMAL, ewNoWait, ExitCode) then
        Log(Format('Could not open the Microsoft download page. Windows error %d.', [ExitCode]));
    end;
  end;
end;
