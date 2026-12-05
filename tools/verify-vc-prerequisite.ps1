$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:GITHUB_REPOSITORY -ne 'zjsheng/Gloside' -or
    $env:GITHUB_REF -ne 'refs/heads/test/alpha2-vc-prerequisite' -or $env:PROCESSOR_ARCHITECTURE -ne 'AMD64' -or
    -not $env:RUNNER_TEMP) {
    throw 'This prerequisite test runs only in the disposable Gloside Windows x64 Actions job.'
}

$evidence = Join-Path $env:RUNNER_TEMP 'gloside-vc-check'
New-Item -ItemType Directory -Path $evidence -Force | Out-Null
$setupName = 'Gloside-0.1.0-alpha.2-windows-x64-setup'
$setup = Join-Path $evidence "$setupName.exe"
$destination = Join-Path $evidence 'installed'
$runtimePage = 'https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist/'
$downloadUrl = 'https://aka.ms/vc14/vc_redist.x64.exe'
$runtimeInstaller = Join-Path $evidence 'vc_redist.x64.exe'
$expectedHash = '71FCCA5840D96E10258EA6D24AF79467AD83C05D8761D65F3BC5D4163EF1B6E7'
$prerequisiteKey = 'SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64'
$views = @([Microsoft.Win32.RegistryView]::Registry64, [Microsoft.Win32.RegistryView]::Registry32)
$runtimeDlls = @('vcruntime140.dll', 'vcruntime140_1.dll', 'msvcp140.dll', 'msvcp140_1.dll')

function Get-RuntimeState {
    foreach ($view in $views) {
        $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey('LocalMachine', $view)
        $key = $base.OpenSubKey($prerequisiteKey)
        try {
            [pscustomobject]@{
                View = $view
                Installed = if ($key) { $key.GetValue('Installed') } else { 0 }
                Version = if ($key) { $key.GetValue('Version') } else { $null }
            }
        } finally {
            if ($key) { $key.Dispose() }
            $base.Dispose()
        }
    }
}

function Get-RedistributableBundles {
    foreach ($path in @('HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*',
                        'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*')) {
        Get-ItemProperty -Path $path -ErrorAction SilentlyContinue |
            Where-Object {
                $_.DisplayName -match '^Microsoft Visual C\+\+ .*Redistributable.*\(x64\)' -and
                $_.DisplayVersion -match '^14\.' -and
                $_.BundleCachePath -and (Test-Path -LiteralPath $_.BundleCachePath)
            }
    }
}

function Assert-MicrosoftSignature($path) {
    $signature = Get-AuthenticodeSignature -LiteralPath $path
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '(?:^|, )CN=Microsoft Corporation(?:,|$)') {
        throw "Invalid Microsoft signature for $path"
    }
}

function Get-SetupControls {
    $ids = @(Get-Process -Name "$setupName*" -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Id)
    if (-not $ids.Count) { return }
    $windows = [System.Windows.Automation.AutomationElement]::RootElement.FindAll(
        [System.Windows.Automation.TreeScope]::Children,
        [System.Windows.Automation.Condition]::TrueCondition)
    foreach ($window in $windows) {
        if ($window.Current.ProcessId -notin $ids) { continue }
        $window
        $window.FindAll([System.Windows.Automation.TreeScope]::Descendants,
            [System.Windows.Automation.Condition]::TrueCondition)
    }
}

function Find-Button($controls, $label) {
    $controls | Where-Object {
        $_.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button -and
        $_.Current.IsEnabled -and -not $_.Current.IsOffscreen -and
        (($_.Current.Name -replace '&', '').Trim()) -match $label
    } | Select-Object -First 1
}

function Invoke-SetupButton($button) {
    $handle = $button.Current.NativeWindowHandle
    if ($handle -and [GlosideSetupTest]::PostMessage([IntPtr]$handle, 0x00F5, [IntPtr]::Zero, [IntPtr]::Zero)) { return }
    $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}

function Find-BrowserRequest {
    Get-CimInstance Win32_Process -Filter "Name = 'msedge.exe' OR Name = 'chrome.exe' OR Name = 'firefox.exe'" |
        Where-Object { $_.CommandLine -and $_.CommandLine.Contains($runtimePage) } |
        Select-Object -First 1 -ExpandProperty Name
}

$os = Get-CimInstance Win32_OperatingSystem
if ($os.Caption -notmatch '^Microsoft Windows Server 2025') {
    throw 'The prerequisite test requires the expected disposable Windows Server 2025 runner.'
}
Write-Host "Testing on $($os.Caption) $($os.Version) $($os.OSArchitecture)"
$releaseUrl = "https://github.com/zjsheng/Gloside/releases/download/v0.1.0-alpha.2/$setupName.exe"
curl.exe --fail --location --retry 2 --max-time 90 --silent --show-error --output $setup $releaseUrl
if ($LASTEXITCODE -ne 0 -or (Get-FileHash -LiteralPath $setup).Hash -cne $expectedHash) {
    throw 'Released setup SHA-256 verification failed.'
}
Write-Host "Verified public Alpha.2 setup SHA-256 $expectedHash"

$before = @(Get-RuntimeState)
Write-Host "Initial VC++ registry state: $($before | ConvertTo-Json -Compress)"
if (@($before | Where-Object { $_.Installed -eq 1 }).Count) {
    $bundles = @(Get-RedistributableBundles | Sort-Object BundleCachePath -Unique)
    if (-not $bundles.Count) { throw 'The runner has a registered runtime but no cached Microsoft uninstall bundle.' }
    foreach ($bundle in $bundles) {
        Assert-MicrosoftSignature $bundle.BundleCachePath
        $uninstallLog = Join-Path $evidence "vc-uninstall-$($bundle.DisplayVersion).log"
        $removal = Start-Process -FilePath $bundle.BundleCachePath -PassThru -Wait -WindowStyle Hidden -ArgumentList @(
            '/uninstall', '/quiet', '/norestart', '/log', ('"{0}"' -f $uninstallLog))
        if ($removal.ExitCode -notin @(0, 3010)) { throw "Microsoft runtime uninstall exit code $($removal.ExitCode)" }
        Write-Host "Microsoft runtime uninstall $($bundle.DisplayVersion) exit $($removal.ExitCode)"
    }
}
$systemPath = [Environment]::SystemDirectory
if ($systemPath -ne (Join-Path $env:windir 'System32')) {
    throw 'Could not establish the x64 system directory.'
}
$leftoverPackages = @(Get-ItemProperty -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*' |
    Where-Object {
        $_.DisplayName -match '^Microsoft Visual C\+\+ \d{4} X64 (?:Additional|Minimum) Runtime - 14\.' -and
        $_.WindowsInstaller -eq 1 -and $_.PSChildName -match '^\{[0-9A-Fa-f-]{36}\}$'
    })
foreach ($package in $leftoverPackages) {
    $msiLog = Join-Path $evidence "vc-msi-uninstall-$($package.PSChildName).log"
    $removal = Start-Process -FilePath (Join-Path $systemPath 'msiexec.exe') -PassThru -Wait -WindowStyle Hidden -ArgumentList @(
        '/uninstall', $package.PSChildName, '/quiet', '/norestart', '/log', ('"{0}"' -f $msiLog))
    if ($removal.ExitCode -notin @(0, 1605, 3010)) { throw "Microsoft MSI uninstall exited $($removal.ExitCode)" }
    Write-Host "Removed $($package.DisplayName): exit $($removal.ExitCode)"
}
$absent = @(Get-RuntimeState)
Write-Host "VC++ registry after removal: $($absent | ConvertTo-Json -Compress)"
$remainingDlls = @($runtimeDlls | Where-Object { Test-Path -LiteralPath (Join-Path $systemPath $_) })
if ($remainingDlls.Count) {
    Write-Host 'Other image components retained shared VC++ files after the Microsoft uninstall.'
    foreach ($name in $remainingDlls) {
        $original = Join-Path $systemPath $name
        $backup = "$name.gloside-vc-test-backup"
        if (Test-Path -LiteralPath (Join-Path $systemPath $backup)) { throw "Unexpected temporary file: $backup" }
        try {
            Rename-Item -LiteralPath $original -NewName $backup
            Write-Host "Temporarily moved the shared $name out of the loader path on the disposable VM."
        } catch [System.IO.IOException] {
            Write-Host "Shared $name is in use and could not be moved."
        } catch [System.UnauthorizedAccessException] {
            Write-Host "Shared $name could not be moved."
        }
    }
}
$remainingDlls = @($runtimeDlls | Where-Object { Test-Path -LiteralPath (Join-Path $systemPath $_) })
Write-Host "Remaining x64 VC++ DLLs: $($remainingDlls -join ', ')"
if ($remainingDlls.Count -eq $runtimeDlls.Count) { throw 'All four x64 runtime DLLs are still present.' }

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class GlosideSetupTest {
    [DllImport("user32.dll", SetLastError = true)]
    public static extern bool PostMessage(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);
}
'@

$negativeLog = Join-Path $evidence 'setup-missing-runtime.log'
$negative = Start-Process -FilePath $setup -PassThru -ArgumentList @(
    '/LANG=english', '/NORESTART', ('/DIR="{0}"' -f $destination), ('/LOG="{0}"' -f $negativeLog))
$deadline = [DateTime]::UtcNow.AddSeconds(65)
$clickedYes = $false
$promptText = ''
$lastNames = @()
while ([DateTime]::UtcNow -lt $deadline -and -not $negative.HasExited) {
    try {
        $controls = @(Get-SetupControls)
        $lastNames = @($controls | ForEach-Object { $_.Current.Name } | Where-Object { $_ } | Select-Object -Unique)
        $prompt = $lastNames | Where-Object { $_ -match 'Open the official Microsoft download page\?' } | Select-Object -First 1
        $yes = Find-Button $controls '^Yes$'
        if ($prompt -and $yes) {
            $promptText = $prompt
            Invoke-SetupButton $yes
            $clickedYes = $true
            break
        }
        $advance = Find-Button $controls '^(Next(?:\s*>)?|Install|OK)$'
        if ($advance) { Invoke-SetupButton $advance }
    } catch [System.Windows.Automation.ElementNotAvailableException] {
        # The native wizard can replace controls between enumeration and invocation.
    }
    Start-Sleep -Milliseconds 450
}
if (-not $clickedYes) { throw "Could not activate the download prompt. Last setup controls: $($lastNames -join ' | ')" }
if ($promptText -notmatch '14\.50\.35719\.0' -or -not $promptText.Contains($runtimePage)) {
    throw "Download dialog did not show the required version and Microsoft URL: $promptText"
}
Write-Host "Observed prerequisite dialog and selected Yes: $promptText"

$deadline = [DateTime]::UtcNow.AddSeconds(35)
$browser = $null
while ([DateTime]::UtcNow -lt $deadline -and -not $browser) {
    $browser = Find-BrowserRequest
    if (-not $browser) { Start-Sleep -Milliseconds 300 }
}
if (-not $browser) { throw 'The browser did not expose a process launched with the official Microsoft URL.' }
Write-Host "Observed browser launch: $browser -> $runtimePage"

$cancelled = $false
$deadline = [DateTime]::UtcNow.AddSeconds(25)
while (-not $negative.HasExited -and [DateTime]::UtcNow -lt $deadline) {
    try {
        $controls = @(Get-SetupControls)
        $button = Find-Button $controls '^OK$'
        if (-not $button) { $button = Find-Button $controls '^(Cancel|Close)$' }
        if (-not $button -and $cancelled) { $button = Find-Button $controls '^Yes$' }
        if ($button) {
            if ($button.Current.Name -match 'Cancel|Close') { $cancelled = $true }
            Invoke-SetupButton $button
        }
    } catch [System.Windows.Automation.ElementNotAvailableException] {}
    Start-Sleep -Milliseconds 400
}
if (-not $negative.HasExited -or $negative.ExitCode -eq 0) { throw 'The missing-runtime setup did not stop as expected.' }
$setupLogText = Get-Content -LiteralPath $negativeLog -Raw
if (-not $setupLogText.Contains($runtimePage) -or $setupLogText -notmatch 'Install or repair the Microsoft Visual C\+\+' -or
    $setupLogText -match 'Could not open the Microsoft download page' -or
    (Test-Path -LiteralPath (Join-Path $destination 'gloside.exe'))) {
    throw 'Missing-runtime log or installed-file check failed.'
}
Write-Host "Setup blocked before installing Gloside. Exit $($negative.ExitCode)."

$page = Invoke-WebRequest -UseBasicParsing -TimeoutSec 35 -Uri $runtimePage
if ($page.StatusCode -ne 200 -or $page.Content -notmatch [regex]::Escape($downloadUrl)) {
    throw 'Microsoft download page did not load with the expected x64 package link.'
}
curl.exe --fail --location --retry 2 --max-time 90 --silent --show-error --output $runtimeInstaller $downloadUrl
if ($LASTEXITCODE -ne 0) { throw 'Microsoft VC++ download failed.' }
Assert-MicrosoftSignature $runtimeInstaller
$runtimeLog = Join-Path $evidence 'vc-install.log'
$installedRuntime = Start-Process -FilePath $runtimeInstaller -PassThru -Wait -WindowStyle Hidden -ArgumentList @(
    '/install', '/quiet', '/norestart', '/log', ('"{0}"' -f $runtimeLog))
if ($installedRuntime.ExitCode -ne 0) { throw "Microsoft VC++ install exited $($installedRuntime.ExitCode)" }
$ready = @(Get-RuntimeState | Where-Object { $_.Installed -eq 1 -and $_.Version -and
    [version]($_.Version -replace '^v', '') -ge [version]'14.50.35719.0' })
if (-not $ready.Count -or @($runtimeDlls | Where-Object { -not (Test-Path -LiteralPath (Join-Path "$env:windir\System32" $_)) }).Count) {
    throw 'The fresh Microsoft x64 runtime is incomplete.'
}
Write-Host "Microsoft-signed VC++ x64 installed successfully: $($ready[0].Version)"

$retryLog = Join-Path $evidence 'setup-after-runtime.log'
$retry = Start-Process -FilePath $setup -PassThru -Wait -WindowStyle Hidden -ArgumentList @(
    '/VERYSILENT', '/SUPPRESSMSGBOXES', '/LANG=english', '/NORESTART',
    ('/DIR="{0}"' -f $destination), ('/LOG="{0}"' -f $retryLog))
if ($retry.ExitCode -ne 0 -or (Get-Content -LiteralPath $retryLog -Raw) -notmatch 'Visual C\+\+ x64 runtime meets the requirement') {
    throw "Gloside retry failed with exit $($retry.ExitCode)"
}
foreach ($filename in @('gloside.exe', 'gloside-ocr.exe')) {
    $info = (Get-Item -LiteralPath (Join-Path $destination $filename)).VersionInfo
    if ($info.ProductName -cne 'Gloside' -or $info.ProductVersion -cne '0.1.0-alpha.2') {
        throw "Unexpected installed binary metadata: $filename"
    }
}
Write-Host 'Gloside Alpha.2 retry installed both release executables. Exit 0.'
