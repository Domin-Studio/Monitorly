"""Reports the start and the result of a job to a heartbeat monitor.

Python 3.9 or newer, no packages. Variables: MONITORLY_URL, MONITORLY_MONITOR,
MONITORLY_HEARTBEAT_TOKEN and, for signed reports, MONITORLY_HEARTBEAT_SECRET.
"""

import contextlib
import hashlib
import hmac
import json
import os
import sys
import time
import urllib.request


def report(event, **details):
    """Sends one report. Monitoring must not break the job, so problems are only printed."""
    try:
        url = os.environ["MONITORLY_URL"].rstrip("/")
        monitor = os.environ["MONITORLY_MONITOR"]
        body = json.dumps(details).encode()
        headers = {
            "Authorization": f"Bearer {os.environ['MONITORLY_HEARTBEAT_TOKEN']}",
            "Content-Type": "application/json",
        }
        secret = os.environ.get("MONITORLY_HEARTBEAT_SECRET")
        if secret:
            timestamp = str(int(time.time() * 1000))
            signature = hmac.new(secret.encode(), f"{timestamp}.".encode() + body, hashlib.sha256)
            headers["X-Monitorly-Timestamp"] = timestamp
            headers["X-Monitorly-Signature"] = f"v1={signature.hexdigest()}"
        request = urllib.request.Request(f"{url}/api/v1/heartbeat/{monitor}/{event}", body, headers)
        for attempt in range(1, 4):
            try:
                with urllib.request.urlopen(request, timeout=10):
                    return
            except OSError:
                if attempt == 3:
                    raise
                time.sleep(attempt)
    except Exception as e:
        print(f"The {event} report was not delivered: {e!r}", file=sys.stderr)


@contextlib.contextmanager
def heartbeat():
    """Reports the start, then success, or a failure when the block raises an exception.

    The block can add `message` and `metadata` to the dictionary it receives.
    """
    details = {}
    report("start")
    try:
        yield details
    except BaseException as e:
        report("fail", **{"message": repr(e), **details})
        raise
    report("success", **details)


if __name__ == "__main__":
    with heartbeat() as details:
        # The job.
        total = sum(range(1_000_000))
        details["message"] = "Calculated a sum"
        details["metadata"] = {"total": total}
