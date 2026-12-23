<#
.SYNOPSIS
    Installs the Monitorly agent on Windows as a scheduled task that starts with the computer.
.DESCRIPTION
    Run it in PowerShell as administrator. Running it again upgrades the program and keeps the
    configuration. See docs/agents.md.
.EXAMPLE
    .\install-agent.ps1 -Server https://monitorly.example.com
#>
[CmdletBinding()]
param(
    # Address of the Monitorly server.
    [string]$Server,
    # File that contains the agent token. Without it, the token is taken from MONITORLY_AGENT_TOKEN or asked for.
    [string]$TokenFile,
    # Version to install instead of the newest, e.g. 1.2.0.
    [string]$Version,
    # Allow checks that look for a running process.
    [switch]$AllowProcess,
    # Accept http:// to a server on a trusted network.
    [switch]$InsecureTransport,
    # Install new signed releases automatically, once a day.
    [switch]$AutoUpdate,
    # Remove the agent but keep its configuration.
    [switch]$Uninstall,
    # With -Uninstall: also remove configuration and state.
    [switch]$Purge
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$Repo = 'https://github.com/Domin-Studio/Monitorly'
$ProgramDir = Join-Path $env:ProgramFiles 'Monitorly'
$Exe = Join-Path $ProgramDir 'monitorly-agent.exe'
$DataDir = Join-Path $env:ProgramData 'Monitorly'
$Config = Join-Path $DataDir 'agent.toml'
$StateDir = Join-Path $DataDir 'state'
$TaskName = 'Monitorly Agent'
$UpdateTaskName = 'Monitorly Agent Update'
$Icacls = Join-Path $env:SystemRoot 'System32\icacls.exe'

# Well-known identifiers, because the account names are translated on localised systems.
$System = '*S-1-5-18'
$Administrators = '*S-1-5-32-544'
$LocalService = '*S-1-5-19'

function Set-Access([string]$Path, [string[]]$Grants) {
    & $Icacls $Path /inheritance:r /grant:r $Grants /Q | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "Could not set the permissions of $Path" }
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

function Stop-Agent {
    Stop-ScheduledTask -TaskName $TaskName -ErrorAction SilentlyContinue
    Get-Process -Name 'monitorly-agent' -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -eq $Exe } | Stop-Process -Force
}

function Get-Release([string]$Directory) {
    if ($env:PROCESSOR_ARCHITECTURE -ne 'AMD64') {
        throw "There is no release for $env:PROCESSOR_ARCHITECTURE. Build the agent from source, see docs/agents.md."
    }
    $asset = 'monitorly-agent-x86_64-pc-windows-msvc.exe'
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
    # Windows PowerShell cannot verify Ed25519 signatures. `monitorly-agent update` does.
    Write-Host 'Checksum verified'
    & $path --version | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'The downloaded program does not start on this system.' }
    return $path
}

function Uninstall-Agent {
    Stop-Agent
    foreach ($name in $TaskName, $UpdateTaskName) {
        if (Get-ScheduledTask -TaskName $name -ErrorAction SilentlyContinue) {
            Unregister-ScheduledTask -TaskName $name -Confirm:$false
        }
    }
    foreach ($file in $Exe, "$Exe.old") { if (Test-Path $file) { Remove-Item -Force $file } }
    if ((Test-Path $ProgramDir) -and -not (Get-ChildItem $ProgramDir)) { Remove-Item $ProgramDir }
    if ($Purge) {
        if (Test-Path $DataDir) { Remove-Item -Recurse -Force $DataDir }
        Write-Host 'Removed the agent and its configuration'
    }
    else { Write-Host "Removed the agent. Its configuration is still in $DataDir" }
}

function Write-Config {
    if ($TokenFile) { $token = (Get-Content -Raw $TokenFile).Trim() }
    elseif ($env:MONITORLY_AGENT_TOKEN) { $token = $env:MONITORLY_AGENT_TOKEN }
    else {
        $secure = Read-Host -AsSecureString 'Agent token (starts with mag_)'
        $token = (New-Object Net.NetworkCredential('', $secure)).Password
    }
    $arguments = @('--config', $Config, 'init', '--server', $Server, '--log-file', (Join-Path $StateDir 'agent.log'))
    if ($AllowProcess) { $arguments += '--allow-process' }
    if ($InsecureTransport) { $arguments += '--insecure-transport' }
    # The token goes through the environment, because arguments are visible to every user.
    $previous = $env:MONITORLY_AGENT_TOKEN
    try {
        $env:MONITORLY_AGENT_TOKEN = $token
        & $Exe @arguments | Out-Null
        if ($LASTEXITCODE -ne 0) { throw 'The configuration was not written.' }
    }
    finally { $env:MONITORLY_AGENT_TOKEN = $previous }
    if ($AutoUpdate) {
        $text = [IO.File]::ReadAllText($Config) -replace '(?m)^auto_update = false', 'auto_update = true'
        [IO.File]::WriteAllText($Config, $text)
    }
    Set-Access $Config @("${System}:F", "${Administrators}:F", "${LocalService}:R")
    Write-Host "Wrote $Config"
}

function Register-Agent {
    $forever = New-TimeSpan -Seconds 0
    $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
        -StartWhenAvailable -ExecutionTimeLimit $forever -RestartCount 999 -RestartInterval (New-TimeSpan -Minutes 1)
    # An account without rights on this computer beyond those of an ordinary user.
    $account = New-ScheduledTaskPrincipal -UserId 'S-1-5-19' -LogonType ServiceAccount -RunLevel Limited
    Register-ScheduledTask -Force -TaskName $TaskName -Description 'Runs Monitorly checks from this computer' `
        -Action (New-ScheduledTaskAction -Execute $Exe -Argument "--config `"$Config`" run") `
        -Trigger (New-ScheduledTaskTrigger -AtStartup) -Settings $settings -Principal $account | Out-Null

    # Replacing a program under Program Files needs more rights than the agent has.
    $script = "& '$Exe' update --check --unattended; if (`$LASTEXITCODE -eq 0) { & '$Exe' update --unattended; " +
        "if (`$LASTEXITCODE -eq 0) { Stop-ScheduledTask -TaskName '$TaskName'; Start-Sleep 2; Start-ScheduledTask -TaskName '$TaskName' } }"
    $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($script))
    $powershell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    if (Select-String -Quiet -Path $Config -Pattern '^auto_update = true') {
        Register-ScheduledTask -Force -TaskName $UpdateTaskName -Description 'Installs new Monitorly agent releases' `
            -Action (New-ScheduledTaskAction -Execute $powershell -Argument "-NoProfile -NonInteractive -EncodedCommand $encoded") `
            -Trigger (New-ScheduledTaskTrigger -Daily -At '03:00' -RandomDelay (New-TimeSpan -Hours 6)) `
            -Settings (New-ScheduledTaskSettingsSet -StartWhenAvailable -ExecutionTimeLimit (New-TimeSpan -Hours 1)) `
            -Principal (New-ScheduledTaskPrincipal -UserId 'S-1-5-18' -LogonType ServiceAccount) | Out-Null
    }
}

$identity = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $identity.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Run this script in PowerShell as administrator.'
}
if ($Uninstall) { Uninstall-Agent; return }
foreach ($path in $DataDir, $StateDir, $Config) { if (Test-Path $path) { Confirm-Owner $path } }
$fresh = -not (Test-Path $Config)
if ($fresh -and -not $Server) { throw 'Give the address of the server with -Server https://...' }

$temp = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid())
New-Item -ItemType Directory $temp | Out-Null
try {
    $download = Get-Release $temp
    New-Item -ItemType Directory -Force $ProgramDir, $DataDir, $StateDir | Out-Null
    # ProgramData is readable by every user unless told otherwise.
    Set-Access $DataDir @("${System}:(OI)(CI)F", "${Administrators}:(OI)(CI)F", "${LocalService}:RX")
    Set-Access $StateDir @("${System}:(OI)(CI)F", "${Administrators}:(OI)(CI)F", "${LocalService}:(OI)(CI)M")
    Stop-Agent
    Copy-Item -Force $download $Exe
    if ($fresh) { Write-Config } else { Write-Host "Keeping the existing $Config; edit that file to change settings" }
    Register-Agent
    Start-ScheduledTask -TaskName $TaskName
}
finally { Remove-Item -Recurse -Force $temp }

for ($i = 0; $i -lt 20; $i++) {
    Start-Sleep 1
    $state = $null
    try { $state = Get-Content -Raw (Join-Path $StateDir 'status.json') -ErrorAction Stop | ConvertFrom-Json } catch { continue }
    if ($state.connected) { Write-Host 'The agent is running and connected'; return }
}
Write-Warning 'The agent is installed but not connected yet.'
& $Exe --config $Config status
Write-Host "Look at its log in $(Join-Path $StateDir 'agent.log')"
