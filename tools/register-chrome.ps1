# Register only this user's unpacked Chrome extension. No elevation is needed.
[CmdletBinding(SupportsShouldProcess, DefaultParameterSetName = 'Install')]
param(
    [Parameter(Mandatory, ParameterSetName = 'Install')]
    [ValidatePattern('^[a-p]{32}$')]
    [string] $ExtensionId,
    [Parameter(ParameterSetName = 'Install')]
    [string] $ExePath = (Join-Path $PSScriptRoot '..\target\release\gloside.exe'),
    [Parameter(Mandatory, ParameterSetName = 'Remove')]
    [switch] $Unregister
)

$ErrorActionPreference = 'Stop'
$name = 'com.gloside.translate'
$directory = Join-Path $env:LOCALAPPDATA 'Gloside\chrome'
$file = Join-Path $directory "$name.json"
$reg = "HKCU:\Software\Google\Chrome\NativeMessagingHosts\$name"
$existing = if (Test-Path -LiteralPath $reg) { (Get-Item -LiteralPath $reg).GetValue('') }
if ($existing -and $existing -ne $file) { throw 'Another host is already registered at this name.' }

if ($Unregister) {
    if ($existing -eq $file -and $PSCmdlet.ShouldProcess($reg, 'Unregister Gloside for Chrome')) {
        Remove-Item -LiteralPath $reg
        if (Test-Path -LiteralPath $file -PathType Leaf) { Remove-Item -LiteralPath $file }
    }
    return
}

$exe = Get-Item -LiteralPath $ExePath
if ($exe.PSIsContainer -or $exe.Name -ine 'gloside.exe') { throw 'Expected a gloside.exe file.' }
if ($ExtensionId -cnotmatch '^[a-p]{32}$') { throw 'Invalid extension ID.' }
$manifest = [ordered]@{
    name = $name
    description = 'Gloside local translation bridge'
    path = $exe.FullName
    type = 'stdio'
    allowed_origins = @("chrome-extension://$ExtensionId/")
} | ConvertTo-Json

if ($PSCmdlet.ShouldProcess($reg, "Register Gloside for extension $ExtensionId")) {
    [System.IO.Directory]::CreateDirectory($directory) | Out-Null
    [System.IO.File]::WriteAllText($file, $manifest, [System.Text.UTF8Encoding]::new($false))
    New-Item -Path $reg -Force | Out-Null
    Set-Item -LiteralPath $reg -Value $file
    Write-Output "Registered $name for this Windows user. Start the same gloside.exe before translating."
}
