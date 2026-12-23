<?php
// Creates a monitor, reads its result, opens an incident, and removes both again.
//
// PHP 8.0 or newer with the curl extension. Variables: MONITORLY_URL and MONITORLY_TOKEN.

declare(strict_types=1);

final class ApiError extends RuntimeException
{
    public function __construct(public int $status, public array $error)
    {
        parent::__construct("$status {$error['code']}: {$error['message']}");
    }
}

function setting(string $name): string
{
    $value = getenv($name);
    if ($value === false || $value === '') {
        fwrite(STDERR, "Set $name\n");
        exit(2);
    }
    return $value;
}

function call(string $method, string $path, ?array $body = null): ?array
{
    $headers = ['Authorization: Bearer ' . setting('MONITORLY_TOKEN')];
    $options = [
        CURLOPT_CUSTOMREQUEST => $method,
        CURLOPT_RETURNTRANSFER => true,
        CURLOPT_TIMEOUT => 30,
    ];
    if ($body !== null) {
        $headers[] = 'Content-Type: application/json';
        $options[CURLOPT_POSTFIELDS] = json_encode($body, JSON_THROW_ON_ERROR);
    }
    for ($attempt = 0; ; $attempt++) {
        $wait = 1;
        $curl = curl_init(rtrim(setting('MONITORLY_URL'), '/') . '/api/v1' . $path);
        curl_setopt_array($curl, $options + [
            CURLOPT_HTTPHEADER => $headers,
            CURLOPT_HEADERFUNCTION => function ($curl, string $line) use (&$wait): int {
                if (stripos($line, 'retry-after:') === 0) {
                    $wait = (int) trim(substr($line, 12));
                }
                return strlen($line);
            },
        ]);
        $text = curl_exec($curl);
        if ($text === false) {
            throw new RuntimeException(curl_error($curl));
        }
        $status = curl_getinfo($curl, CURLINFO_RESPONSE_CODE);
        if ($status === 429 && $attempt < 2) {
            sleep($wait);
            continue;
        }
        $answer = json_decode($text, true);
        if ($status >= 400) {
            throw new ApiError($status, $answer['error'] ?? ['code' => 'unknown', 'message' => substr($text, 0, 200)]);
        }
        return $answer;
    }
}

/** All entries of a list, page by page. */
function every(string $path): Generator
{
    $cursor = null;
    do {
        $page = call('GET', $path . '?' . http_build_query(['limit' => 200, 'cursor' => $cursor]));
        foreach ($page['data'] as $entry) {
            yield $entry;
        }
        $cursor = $page['next_cursor'];
    } while ($cursor !== null);
}

// A token belongs to one organisation.
$org = '/orgs/' . call('GET', '/me')['organisations'][0]['id'];

$monitor = call('POST', "$org/monitors", [
    'name' => 'API example',
    'spec' => ['type' => 'http', 'url' => 'https://example.com'],
    'settings' => ['interval_secs' => 300],
])['monitor']['id'];
echo "Created $monitor\n";
try {
    // The first check runs at once.
    for ($i = 0; $i < 30; $i++) {
        $state = call('GET', "$org/monitors/$monitor");
        if ($state['last_check_at'] !== null) {
            break;
        }
        sleep(1);
    }
    echo "Status: {$state['status']}\n";

    $day = call('GET', "$org/monitors/$monitor/uptime")['1'];
    echo "Uptime in the last 24 hours: {$day['uptime_pct']} %\n";
    echo "Average response time: {$day['avg_ms']} ms\n";

    $incident = call('POST', "$org/incidents", [
        'title' => 'API example',
        'message' => 'Opened by a program.',
        'severity' => 'minor',
        'monitor_ids' => [$monitor],
    ])['id'];
    echo "Opened $incident\n";
    call('POST', "$org/incidents/$incident/updates", ['status' => 'resolved', 'message' => 'All good.']);
    call('DELETE', "$org/incidents/$incident");
} finally {
    call('DELETE', "$org/monitors/$monitor");
}
echo "Removed the monitor and the incident\n";
echo iterator_count(every("$org/monitors")), " other monitors\n";
