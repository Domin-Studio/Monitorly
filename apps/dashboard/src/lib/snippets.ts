export interface SnippetInput {
  /** Public address without a trailing slash. */
  origin: string;
  monitorId: string;
  /** A placeholder unless the token was just created. */
  token: string;
  secret: string;
  signed: boolean;
  /** Five-field cron expression used by the cron example. */
  cron: string;
}
export interface Snippet {
  id: string;
  name: string;
  file: string;
  code: string;
  note?: string;
}

export const TOKEN_PLACEHOLDER = "YOUR_HEARTBEAT_TOKEN";
export const SECRET_PLACEHOLDER = "YOUR_SIGNING_SECRET";

/** Runs a job with start, success and failure reports, in the language people already use for it. */
export function heartbeatSnippets(input: SnippetInput): Snippet[] {
  const { token, secret, signed, cron } = input;
  const url = `${input.origin}/heartbeat/${input.monitorId}`;

  const shellReport = signed
    ? `report() {
  ts=$(date +%s%3N)
  sig=$(printf '%s.%s' "$ts" "$2" | openssl dgst -sha256 -hmac "$SECRET" | sed 's/^.* //')
  curl -fsS -m 10 --retry 3 -o /dev/null -X POST "$URL/$1" \\
    -H "Authorization: Bearer $TOKEN" \\
    -H "Content-Type: application/json" \\
    -H "X-Monitorly-Timestamp: $ts" \\
    -H "X-Monitorly-Signature: v1=$sig" \\
    -d "$2" || true
}`
    : `report() {
  curl -fsS -m 10 --retry 3 -o /dev/null -X POST "$URL/$1" \\
    -H "Authorization: Bearer $TOKEN" \\
    -H "Content-Type: application/json" \\
    -d "$2" || true
}`;
  const shell = `#!/usr/bin/env bash
URL="${url}"
TOKEN="${token}"
${signed ? `SECRET="${secret}"\n` : ""}
${shellReport}

report start '{}'
/path/to/your-job.sh
code=$?
# A code other than 0 counts as a failure.
report success "{\\"exit_code\\":$code}"
exit $code
`;

  const powershell = `$Url = "${url}"
$Token = "${token}"
${signed ? `$Secret = "${secret}"\n` : ""}
function Send-Heartbeat([string]$Phase, [hashtable]$Data) {
  $body = $Data | ConvertTo-Json -Compress
  $headers = @{ Authorization = "Bearer $Token" }
${
  signed
    ? `  $ts = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
  $hmac = [System.Security.Cryptography.HMACSHA256]::new([Text.Encoding]::UTF8.GetBytes($Secret))
  $hash = $hmac.ComputeHash([Text.Encoding]::UTF8.GetBytes("$ts.$body"))
  $headers["X-Monitorly-Timestamp"] = "$ts"
  $headers["X-Monitorly-Signature"] = "v1=" + (-join ($hash | ForEach-Object { $_.ToString("x2") }))
`
    : ""
}  try {
    Invoke-RestMethod "$Url/$Phase" -Method Post -Headers $headers -Body $body -ContentType "application/json" -TimeoutSec 10 | Out-Null
  } catch { Write-Warning "Heartbeat not sent: $_" }
}

Send-Heartbeat "start" @{}
try {
  & "C:\\Jobs\\your-job.ps1"
  Send-Heartbeat "success" @{ message = "Done" }
} catch {
  Send-Heartbeat "fail" @{ message = "$_" }
  throw
}
`;

  const python = `${signed ? "import hashlib\nimport hmac\n" : ""}import json
import time
import urllib.request

URL = "${url}"
TOKEN = "${token}"
${signed ? `SECRET = "${secret}"\n` : ""}

def report(phase, **data):
    body = json.dumps(data)
    headers = {"Authorization": f"Bearer {TOKEN}", "Content-Type": "application/json"}
${
  signed
    ? `    ts = str(int(time.time() * 1000))
    digest = hmac.new(SECRET.encode(), f"{ts}.{body}".encode(), hashlib.sha256)
    headers["X-Monitorly-Timestamp"] = ts
    headers["X-Monitorly-Signature"] = "v1=" + digest.hexdigest()
`
    : ""
}    request = urllib.request.Request(f"{URL}/{phase}", body.encode(), headers, method="POST")
    try:
        urllib.request.urlopen(request, timeout=10).close()
    except OSError as error:
        print(f"Heartbeat not sent: {error}")


report("start")
started = time.monotonic()
try:
    run_job()  # your code
except Exception as error:
    report("fail", message=str(error))
    raise
report("success", duration_ms=int((time.monotonic() - started) * 1000))
`;

  const node = `${signed ? 'import { createHmac } from "node:crypto";\n\n' : ""}const URL = "${url}";
const TOKEN = "${token}";
${signed ? `const SECRET = "${secret}";\n` : ""}
async function report(phase, data = {}) {
  const body = JSON.stringify(data);
  const headers = { Authorization: \`Bearer \${TOKEN}\`, "Content-Type": "application/json" };
${
  signed
    ? `  const ts = String(Date.now());
  headers["X-Monitorly-Timestamp"] = ts;
  headers["X-Monitorly-Signature"] = "v1=" + createHmac("sha256", SECRET).update(\`\${ts}.\${body}\`).digest("hex");
`
    : ""
}  await fetch(\`\${URL}/\${phase}\`, { method: "POST", headers, body, signal: AbortSignal.timeout(10_000) })
    .catch((error) => console.warn("Heartbeat not sent:", error.message));
}

await report("start");
const started = Date.now();
try {
  await runJob(); // your code
  await report("success", { duration_ms: Date.now() - started });
} catch (error) {
  await report("fail", { message: String(error) });
  throw error;
}
`;

  const rust = `// Cargo.toml: ureq = { version = "3", features = ["json"] }, serde_json = "1"${signed ? ', hmac = "0.12", sha2 = "0.10", hex = "0.4"' : ""}
use serde_json::{Value, json};
${signed ? "use hmac::{Hmac, Mac};\nuse sha2::Sha256;\nuse std::time::{SystemTime, UNIX_EPOCH};\n" : ""}
const URL: &str = "${url}";
const TOKEN: &str = "${token}";
${signed ? `const SECRET: &str = "${secret}";\n` : ""}
fn report(phase: &str, data: Value) {
    let body = data.to_string();
    let request = ureq::post(format!("{URL}/{phase}"))
        .header("Authorization", format!("Bearer {TOKEN}"))
        .header("Content-Type", "application/json");
${
  signed
    ? `    let ts = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    let mut mac = Hmac::<Sha256>::new_from_slice(SECRET.as_bytes()).expect("any key length works");
    mac.update(format!("{ts}.{body}").as_bytes());
    let request = request
        .header("X-Monitorly-Timestamp", ts.to_string())
        .header("X-Monitorly-Signature", format!("v1={}", hex::encode(mac.finalize().into_bytes())));
`
    : ""
}    if let Err(error) = request.send(body.as_str()) {
        eprintln!("Heartbeat not sent: {error}");
    }
}

fn main() {
    report("start", json!({}));
    match run_job() {
        Ok(()) => report("success", json!({})),
        Err(error) => report("fail", json!({ "message": error.to_string() })),
    }
}
`;

  const php = `<?php
const URL = '${url}';
const TOKEN = '${token}';
${signed ? `const SECRET = '${secret}';\n` : ""}
function report(string $phase, array $data = []): void
{
    $body = json_encode((object) $data);
    $headers = ['Authorization: Bearer ' . TOKEN, 'Content-Type: application/json'];
${
  signed
    ? `    $ts = (string) (int) (microtime(true) * 1000);
    $headers[] = 'X-Monitorly-Timestamp: ' . $ts;
    $headers[] = 'X-Monitorly-Signature: v1=' . hash_hmac('sha256', $ts . '.' . $body, SECRET);
`
    : ""
}    $curl = curl_init(URL . '/' . $phase);
    curl_setopt_array($curl, [
        CURLOPT_POST => true,
        CURLOPT_POSTFIELDS => $body,
        CURLOPT_HTTPHEADER => $headers,
        CURLOPT_RETURNTRANSFER => true,
        CURLOPT_TIMEOUT => 10,
    ]);
    if (curl_exec($curl) === false) {
        error_log('Heartbeat not sent: ' . curl_error($curl));
    }
}

report('start');
try {
    run_job(); // your code
    report('success');
} catch (Throwable $error) {
    report('fail', ['message' => $error->getMessage()]);
    throw $error;
}
`;

  const cronSimple = `# crontab -e
${cron} /path/to/your-job.sh && curl -fsS -m 10 --retry 3 -o /dev/null -H "Authorization: Bearer ${token}" "${url}" || curl -fsS -m 10 -o /dev/null -H "Authorization: Bearer ${token}" "${url}/fail"
`;
  const cronSigned = `# crontab -e
# Save the Bash example as /usr/local/bin/with-heartbeat.sh; it signs every request.
${cron} /usr/local/bin/with-heartbeat.sh
`;

  const task = `# Save the PowerShell example as C:\\Jobs\\with-heartbeat.ps1, then run this once as administrator.
$action = New-ScheduledTaskAction -Execute "powershell.exe" \`
  -Argument '-NoProfile -ExecutionPolicy Bypass -File "C:\\Jobs\\with-heartbeat.ps1"'
$trigger = New-ScheduledTaskTrigger -Daily -At 2am
Register-ScheduledTask -TaskName "Job with heartbeat" -Action $action -Trigger $trigger -User "SYSTEM" -RunLevel Highest
`;

  const docker = `# compose.yaml: runs the job on a schedule and reports the result.
# with-heartbeat.sh is the Bash example.
services:
  job:
    image: your-image
    restart: unless-stopped
    volumes:
      - ./with-heartbeat.sh:/usr/local/bin/with-heartbeat.sh:ro
    entrypoint: ["/bin/sh", "-c"]
    command:
      - while true; do bash /usr/local/bin/with-heartbeat.sh; sleep 3600; done
`;

  return [
    {
      id: "bash",
      name: "Bash",
      file: "with-heartbeat.sh",
      code: shell,
      note: signed ? "Needs curl, openssl and GNU date." : undefined,
    },
    { id: "powershell", name: "PowerShell", file: "with-heartbeat.ps1", code: powershell },
    { id: "python", name: "Python", file: "job.py", code: python, note: "Uses only the standard library." },
    {
      id: "node",
      name: "Node.js",
      file: "job.mjs",
      code: node,
      note: "Node.js 18 or newer, no packages needed.",
    },
    { id: "rust", name: "Rust", file: "main.rs", code: rust },
    { id: "php", name: "PHP", file: "job.php", code: php },
    {
      id: "cron",
      name: "cron",
      file: "crontab",
      code: signed ? cronSigned : cronSimple,
      note: signed ? undefined : "The short form reports success or failure, but not the start.",
    },
    { id: "task", name: "Windows Task Scheduler", file: "register-task.ps1", code: task },
    { id: "docker", name: "Docker", file: "compose.yaml", code: docker },
  ];
}
