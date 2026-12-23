<#
.SYNOPSIS
    Installs the Monitorly server on Windows as a scheduled task that starts with the computer.
.DESCRIPTION
    Run it in PowerShell as administrator. Running it again upgrades the program and keeps data and
    settings. See docs/installation.md.
.EXAMPLE
    .\install-server.ps1 -PublicUrl http://monitor.example.lan:8080
#>
[CmdletBinding()]
param(
    # Address that people will open in the browser.
    [string]$PublicUrl = 'http://localhost:8080',
    # Address and port to listen on. The default is reachable from this computer only.
    [string]$Bind = '127.0.0.1:8080',
    # Version to install instead of the newest, e.g. 1.2.0.
    [string]$Version,
    # Install this file instead of downloading a release.
    [string]$Program,
    # Remove the server but keep its data and settings.
    [switch]$Uninstall
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$Repo = 'https://github.com/Domin-Studio/Monitorly'
$ProgramDir = Join-Path $env:ProgramFiles 'Monitorly Server'
$Exe = Join-Path $ProgramDir 'monitorly-server.exe'
$DataDir = Join-Path $env:ProgramData 'Monitorly Server'
$Settings = Join-Path $DataDir 'server.env'
$LogFile = Join-Path $DataDir 'server.log'
$TaskName = 'Monitorly Server'

$identity = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $identity.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Run this script in PowerShell as administrator.'
}

# Every user may create folders in ProgramData. Someone could have prepared this one, with settings of
# their choice in it and the right to change it later, so only administrators' folders are used.
function Confirm-Owner([string]$Path) {
    $item = Get-Item -Force $Path
    $owner = (Get-Acl $Path).GetOwner([Security.Principal.SecurityIdentifier]).Value
    $trusted = 'S-1-5-18', 'S-1-5-32-544', 'S-1-5-19', [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $trusted -notcontains $owner) {
        throw "$Path was not created by an administrator. Look at what is in it, remove it and run this script again."
    }
}

function Stop-Server {
    Stop-ScheduledTask -TaskName $TaskName -ErrorAction SilentlyContinue
    Get-Process -Name 'monitorly-server' -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -eq $Exe } | Stop-Process -Force -PassThru | Wait-Process -Timeout 30
}

function Get-Release([string]$Directory) {
    if ($env:PROCESSOR_ARCHITECTURE -ne 'AMD64') { throw "There is no release for $env:PROCESSOR_ARCHITECTURE." }
    $asset = 'monitorly-server-x86_64-pc-windows-msvc.exe'
    if ($Version) { $base = "$Repo/releases/download/v$($Version.TrimStart('v'))" }
    else { $base = "$Repo/releases/latest/download" }
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    Write-Host "Downloading $asset"
    foreach ($file in 'SHA256SUMS', $asset) {
        Invoke-WebRequest -UseBasicParsing -Uri "$base/$file" -OutFile (Join-Path $Directory $file)
    }
    $path = Join-Path $Directory $asset
    $want = Get-Content (Join-Path $Directory 'SHA256SUMS') |
        ForEach-Object { , ($_ -split '\s+\*?', 2) } |
        Where-Object { $_[1] -eq $asset } | Select-Object -First 1 | ForEach-Object { $_[0] }
    if (-not $want) { throw "SHA256SUMS does not list $asset" }
    if ((Get-FileHash -Algorithm SHA256 $path).Hash -ne $want) {
        throw "The checksum of $asset is wrong. Nothing was installed."
    }
    Write-Host 'Checksum verified'
    return $path
}

if ($Uninstall) {
    Stop-Server
    if (Get-ScheduledTask -TaskName $TaskName -ErrorAction SilentlyContinue) {
        Unregister-ScheduledTask -TaskName $TaskName -Confirm:$false
    }
    if (Test-Path $Exe) { Remove-Item -Force $Exe }
    if ((Test-Path $ProgramDir) -and -not (Get-ChildItem $ProgramDir)) { Remove-Item $ProgramDir }
    Write-Host "Removed the server. Its data and settings are still in $DataDir"
    return
}

foreach ($path in $DataDir, $Settings) { if (Test-Path $path) { Confirm-Owner $path } }

$temp = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid())
New-Item -ItemType Directory $temp | Out-Null
$setupToken = $null
try {
    $source = if ($Program) { (Resolve-Path $Program).Path } else { Get-Release $temp }
    & $source --version | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'The program does not start on this system.' }

    New-Item -ItemType Directory -Force $ProgramDir, $DataDir | Out-Null
    # Well-known identifiers, because account names are translated: SYSTEM, Administrators, LOCAL SERVICE.
    # ProgramData is readable by every user unless told otherwise.
    & (Join-Path $env:SystemRoot 'System32\icacls.exe') $DataDir /inheritance:r /grant:r '*S-1-5-18:(OI)(CI)F' `
        '*S-1-5-32-544:(OI)(CI)F' '*S-1-5-19:(OI)(CI)M' /Q | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "Could not set the permissions of $DataDir" }

    if (Test-Path $Settings) { Write-Host "Keeping the existing $Settings" }
    else {
        $bytes = New-Object byte[] 24
        [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
        $setupToken = -join ($bytes | ForEach-Object { $_.ToString('x2') })
        [IO.File]::WriteAllLines($Settings, @(
                '# Settings of the Monitorly server. After a change, restart the scheduled task "Monitorly Server".'
                '# All settings are explained in docs/configuration.md.'
                "MONITORLY_PUBLIC_URL=$PublicUrl"
                "MONITORLY_BIND=$Bind"
                "MONITORLY_DATA_DIR=$DataDir"
                "MONITORLY_LOG_FILE=$LogFile"
                "MONITORLY_SETUP_TOKEN=$setupToken"
            ))
    }
    Stop-Server
    Copy-Item -Force $source $Exe

    $options = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable `
        -ExecutionTimeLimit (New-TimeSpan -Seconds 0) -RestartCount 999 -RestartInterval (New-TimeSpan -Minutes 1)
    # LOCAL SERVICE has no more rights on this computer than an ordinary user.
    Register-ScheduledTask -Force -TaskName $TaskName -Description 'Monitoring, incidents and status pages' `
        -Action (New-ScheduledTaskAction -Execute $Exe -Argument "--env-file `"$Settings`"") `
        -Trigger (New-ScheduledTaskTrigger -AtStartup) -Settings $options `
        -Principal (New-ScheduledTaskPrincipal -UserId 'S-1-5-19' -LogonType ServiceAccount -RunLevel Limited) | Out-Null
    Start-ScheduledTask -TaskName $TaskName
}
finally { Remove-Item -Recurse -Force $temp }

for ($i = 0; $i -lt 30; $i++) {
    Start-Sleep 1
    & $Exe --env-file $Settings healthcheck 2>$null | Out-Null
    if ($LASTEXITCODE -eq 0) {
        Write-Host "Monitorly is running. Open $PublicUrl"
        if ($setupToken) { Write-Host "Setup token: $setupToken" }
        return
    }
}
Write-Warning "The server does not answer yet. Look at $LogFile"
