# Creates a monitor, reads its result, opens an incident, and removes both again.
#
# Windows PowerShell 5.1 or PowerShell 7. Variables: MONITORLY_URL and MONITORLY_TOKEN.

$ErrorActionPreference = 'Stop'
if (-not $env:MONITORLY_URL -or -not $env:MONITORLY_TOKEN) { throw 'Set MONITORLY_URL and MONITORLY_TOKEN' }
$base = $env:MONITORLY_URL.TrimEnd('/') + '/api/v1'

function Invoke-Monitorly {
    param([string] $Method, [string] $Path, $Body)
    $request = @{
        Method     = $Method
        Uri        = $base + $Path
        Headers    = @{ Authorization = "Bearer $env:MONITORLY_TOKEN" }
        TimeoutSec = 30
    }
    if ($null -ne $Body) {
        $request.ContentType = 'application/json'
        # As bytes, because Windows PowerShell does not send text as UTF-8.
        $request.Body = [Text.Encoding]::UTF8.GetBytes((ConvertTo-Json $Body -Depth 20 -Compress))
    }
    try {
        Invoke-RestMethod @request
    } catch {
        # The answer of the API, such as {"error":{"code":"not_found","message":"..."}}
        if ($_.ErrorDetails.Message) { throw "$Method ${Path}: $($_.ErrorDetails.Message)" }
        throw
    }
}

# A token belongs to one organisation.
$org = '/orgs/' + (Invoke-Monitorly GET '/me').organisations[0].id

$monitor = (Invoke-Monitorly POST "$org/monitors" @{
    name     = 'API example'
    spec     = @{ type = 'http'; url = 'https://example.com' }
    settings = @{ interval_secs = 300 }
}).monitor.id
"Created $monitor"
try {
    # The first check runs at once.
    foreach ($i in 1..30) {
        $state = Invoke-Monitorly GET "$org/monitors/$monitor"
        if ($null -ne $state.last_check_at) { break }
        Start-Sleep -Seconds 1
    }
    "Status: $($state.status)"

    $day = (Invoke-Monitorly GET "$org/monitors/$monitor/uptime").'1'
    "Uptime in the last 24 hours: $($day.uptime_pct) %"
    "Average response time: $($day.avg_ms) ms"

    $incident = (Invoke-Monitorly POST "$org/incidents" @{
        title       = 'API example'
        message     = 'Opened by a program.'
        severity    = 'minor'
        monitor_ids = @($monitor)
    }).id
    "Opened $incident"
    $null = Invoke-Monitorly POST "$org/incidents/$incident/updates" @{ status = 'resolved'; message = 'All good.' }
    $null = Invoke-Monitorly DELETE "$org/incidents/$incident"
} finally {
    $null = Invoke-Monitorly DELETE "$org/monitors/$monitor"
}
'Removed the monitor and the incident'

# Lists come in pages.
$count = 0
$cursor = $null
do {
    $query = '?limit=200'
    if ($cursor) { $query += '&cursor=' + [uri]::EscapeDataString($cursor) }
    $page = Invoke-Monitorly GET "$org/monitors$query"
    $count += @($page.data).Count
    $cursor = $page.next_cursor
} while ($cursor)
"$count other monitors"
