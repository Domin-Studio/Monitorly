<#
.SYNOPSIS
Creates a daily task in the Windows Task Scheduler that runs a program through heartbeat.ps1.

.EXAMPLE
.\register-task.ps1 -Name 'Nightly backup' -Program C:\Tools\backup.exe -At 03:00 `
    -Url https://monitor.example.com -Monitor mon_... -TokenFile C:\Tools\heartbeat-token.txt

The task runs as the current user while that user is signed in. Use -WhatIf to see it without creating
it. Delete it again with: Unregister-ScheduledTask 'Nightly backup'
#>
[CmdletBinding(SupportsShouldProcess)]
param(
    [Parameter(Mandatory)] [string] $Name,
    [Parameter(Mandatory)] [string] $Program,
    [Parameter(Mandatory)] [datetime] $At,
    [Parameter(Mandatory)] [string] $Url,
    [Parameter(Mandatory)] [string] $Monitor,
    # Contains only the token. Other users should not be able to read it.
    [Parameter(Mandatory)] [string] $TokenFile
)

$script = Join-Path $PSScriptRoot 'heartbeat.ps1'
$arguments = "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File `"$script`" -Program `"$Program`" " +
    "-Url `"$Url`" -Monitor `"$Monitor`" -TokenFile `"$TokenFile`""

$action = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument $arguments
$trigger = New-ScheduledTaskTrigger -Daily -At $At
# A computer that was off at the planned time catches up when it is on again.
$settings = New-ScheduledTaskSettingsSet -StartWhenAvailable -MultipleInstances IgnoreNew

if ($PSCmdlet.ShouldProcess($Name, "Create a task that runs: powershell.exe $arguments")) {
    Register-ScheduledTask -TaskName $Name -Action $action -Trigger $trigger -Settings $settings
}
