; Build through package-windows.py, which checks the Microsoft installer
; and generates the explicit list of application files.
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
english.RuntimeStartFailed=Windows could not start the Microsoft Visual C++ x64 installer (error %1). Retry setup and accept the Windows permission prompt if it appears.
zhcn.RuntimeStartFailed=无法启动 Microsoft Visual C++ x64 运行库安装程序（错误 %1）。请重试，如有 Windows 权限提示，请允许安装。
english.RuntimeInstallFailed=Microsoft Visual C++ x64 setup did not install the required runtime (exit code %1). Install or repair it and retry Gloside setup.
zhcn.RuntimeInstallFailed=Microsoft Visual C++ x64 安装程序未装好所需的运行库（退出代码 %1）。请安装或修复该运行库后重试 Gloside 安装。
english.RuntimeFileInvalid=The bundled Microsoft Visual C++ installer failed verification. Download the Gloside installer again.
zhcn.RuntimeFileInvalid=安装包内的 Microsoft Visual C++ 安装程序未通过校验。请重新下载 Gloside 安装包。
english.RuntimeRestart=Gloside is installed. Restart Windows before opening Gloside to finish setting up the Microsoft Visual C++ runtime.
zhcn.RuntimeRestart=Gloside 已安装。请先重启 Windows，使 Microsoft Visual C++ 运行库安装生效，再打开 Gloside。

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#RedistPath}"; DestName: "vc_redist.x64.exe"; Flags: dontcopy noencryption nocompression
#include FilesInclude

[Icons]
Name: "{group}\Gloside"; Filename: "{app}\gloside.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\Gloside"; Filename: "{app}\gloside.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\gloside.exe"; WorkingDir: "{app}"; Description: "{cm:LaunchProgram,Gloside}"; Flags: nowait postinstall skipifsilent runasoriginaluser; Check: MayLaunchApp

[Code]
const
  RuntimeKey = 'SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64';

var
  RuntimeNeedsRestart: Boolean;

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
  RedistExe, Parameters: String;
  ExitCode: Integer;
begin
  Result := '';
  if RuntimeIsReady then
  begin
    Log('Visual C++ x64 runtime already meets the requirement. Skipping the bundled installer.');
    Exit;
  end;

  if RuntimeVersionIsSupported(HKLM64) or RuntimeVersionIsSupported(HKLM32) then
    Parameters := '/repair /norestart'
  else
    Parameters := '/install /norestart';
  if WizardSilent then
    Parameters := Parameters + ' /quiet'
  else
    Parameters := Parameters + ' /passive';

  RedistExe := ExpandConstant('{tmp}\vc_redist.x64.exe');
  try
    ExtractTemporaryFile('vc_redist.x64.exe');
    if CompareText(GetSHA256OfFile(RedistExe), '{#RedistSHA256}') <> 0 then
    begin
      Result := CustomMessage('RuntimeFileInvalid');
      Exit;
    end;
  except
    Log(GetExceptionMessage);
    Result := CustomMessage('RuntimeFileInvalid');
    Exit;
  end;

  Log('Running the verified Microsoft Visual C++ x64 installer.');
  if not ShellExec('runas', RedistExe, Parameters, '', SW_SHOWNORMAL,
    ewWaitUntilTerminated, ExitCode) then
  begin
    Log(Format('Could not start Visual C++ setup. Windows error %d.', [ExitCode]));
    Result := FmtMessage(CustomMessage('RuntimeStartFailed'), [IntToStr(ExitCode)]);
    Exit;
  end;

  Log(Format('Visual C++ setup exit code %d.', [ExitCode]));
  RuntimeNeedsRestart := (ExitCode = 3010) or (ExitCode = 1641);
  { 1638 can mean a second installer supplied a newer runtime. Verify the result. }
  if (not RuntimeNeedsRestart) and
    (((ExitCode <> 0) and (ExitCode <> 1638)) or (not RuntimeIsReady)) then
    Result := FmtMessage(CustomMessage('RuntimeInstallFailed'), [IntToStr(ExitCode)]);
end;

function MayLaunchApp: Boolean;
begin
  Result := not RuntimeNeedsRestart;
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if (CurPageID = wpFinished) and RuntimeNeedsRestart then
    WizardForm.FinishedLabel.Caption := CustomMessage('RuntimeRestart');
end;

function GetCustomSetupExitCode: Integer;
begin
  if RuntimeNeedsRestart then
    Result := 3010
  else
    Result := 0;
end;
