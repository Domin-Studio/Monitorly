<?php
// Reports the start and the result of a job to a heartbeat monitor.
//
// PHP 8.0 or newer with the curl extension. Variables: MONITORLY_URL, MONITORLY_MONITOR,
// MONITORLY_HEARTBEAT_TOKEN and, for signed reports, MONITORLY_HEARTBEAT_SECRET.

declare(strict_types=1);

/** Sends one report. Monitoring must not break the job, so problems are only printed. */
function report(string $event, array $details = []): void
{
    $url = rtrim((string) getenv('MONITORLY_URL'), '/')
        . '/api/v1/heartbeat/' . getenv('MONITORLY_MONITOR') . '/' . $event;
    // The cast makes an empty array an object.
    $body = (string) json_encode((object) $details, JSON_INVALID_UTF8_SUBSTITUTE);
    $headers = [
        'Authorization: Bearer ' . getenv('MONITORLY_HEARTBEAT_TOKEN'),
        'Content-Type: application/json',
    ];
    $secret = (string) getenv('MONITORLY_HEARTBEAT_SECRET');
    if ($secret !== '') {
        $timestamp = (string) (int) (microtime(true) * 1000);
        $headers[] = "X-Monitorly-Timestamp: $timestamp";
        $headers[] = 'X-Monitorly-Signature: v1=' . hash_hmac('sha256', "$timestamp.$body", $secret);
    }
    for ($attempt = 1; $attempt <= 3; $attempt++) {
        $curl = curl_init($url);
        curl_setopt_array($curl, [
            CURLOPT_POSTFIELDS => $body,
            CURLOPT_HTTPHEADER => $headers,
            CURLOPT_RETURNTRANSFER => true,
            CURLOPT_TIMEOUT => 10,
        ]);
        $answer = curl_exec($curl);
        $status = curl_getinfo($curl, CURLINFO_RESPONSE_CODE);
        if ($answer !== false && $status === 200) {
            return;
        }
        $problem = $answer === false ? curl_error($curl) : "$status $answer";
        if ($attempt < 3) {
            sleep($attempt);
        }
    }
    fwrite(STDERR, "The $event report was not delivered: $problem\n");
}

/** Runs a job. The array it returns becomes `message` and `metadata` of the report. */
function with_heartbeat(callable $job): void
{
    report('start');
    try {
        $details = $job();
    } catch (Throwable $e) {
        report('fail', ['message' => $e->getMessage()]);
        throw $e;
    }
    report('success', $details ?? []);
}

with_heartbeat(function (): array {
    // The job.
    $total = array_sum(range(1, 100000));
    return ['message' => 'Calculated a sum', 'metadata' => ['total' => $total]];
});
