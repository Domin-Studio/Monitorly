<#
.SYNOPSIS
Runs a program and reports its start and its result to a heartbeat monitor.

.DESCRIPTION
Works with Windows PowerShell 5.1 and PowerShell 7. The exit code is the one of the program. When a
report cannot be delivered, the program still runs and only a warning is printed.

.EXAMPLE
.\heartbeat.ps1 -Program C:\Tools\backup.exe -Arguments '--full'

Reads MONITORLY_URL, MONITORLY_MONITOR, MONITORLY_HEARTBEAT_TOKEN and, for signed reports,
MONITORLY_HEARTBEAT_SECRET from the environment.
#>
param(
    [Parameter(Mandatory)] [string] $Program,
    [string[]] $Arguments = @(),
    [string] $Url = $env:MONITORLY_URL,
    [string] $Monitor = $env:MONITORLY_MONITOR,
    # File that contains the token, instead of the variable.
    [string] $TokenFile
)

# Windows PowerShell does not offer TLS 1.2 on older systems by itself.
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

function Send-Heartbeat([string] $Kind, [hashtable] $Report) {
    try {
        $token = $env:MONITORLY_HEARTBEAT_TOKEN
        if ($TokenFile) { $token = (Get-Content -LiteralPath $TokenFile -Raw -ErrorAction Stop).Trim() }
        $body = ConvertTo-Json $Report -Compress
        $headers = @{ Authorization = "Bearer $token" }
        if ($env:MONITORLY_HEARTBEAT_SECRET) {
            $timestamp = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
            $hmac = New-Object Security.Cryptography.HMACSHA256
            $hmac.Key = [Text.Encoding]::UTF8.GetBytes($env:MONITORLY_HEARTBEAT_SECRET)
            $hash = $hmac.ComputeHash([Text.Encoding]::UTF8.GetBytes("$timestamp.$body"))
            $headers['X-Monitorly-Timestamp'] = "$timestamp"
            $headers['X-Monitorly-Signature'] = 'v1=' + [BitConverter]::ToString($hash).Replace('-', '').ToLower()
        }
        $address = $Url.TrimEnd('/') + "/api/v1/heartbeat/$Monitor/$Kind"
        foreach ($attempt in 1..3) {
            try {
                $null = Invoke-RestMethod -Method Post -Uri $address -Headers $headers -TimeoutSec 10 `
                    -ContentType 'application/json; charset=utf-8' -Body ([Text.Encoding]::UTF8.GetBytes($body)) -ErrorAction Stop
                return
            } catch {
                if ($attempt -eq 3) { throw }
                Start-Sleep -Seconds $attempt
            }
        }
    } catch {
        Write-Warning "The $Kind report was not delivered: $($_.Exception.Message)"
    }
}

Send-Heartbeat start @{}
$global:LASTEXITCODE = 0
try {
    & $Program @Arguments
    $code = $LASTEXITCODE
    $report = @{ exit_code = $code }
} catch {
    # The program could not be started.
    Write-Warning $_.Exception.Message
    $code = 127
    $report = @{ exit_code = $code; message = $_.Exception.Message }
}
# An exit code other than 0 counts as a failure.
Send-Heartbeat success $report
exit $code
