"""Creates a monitor, reads its result, opens an incident, and removes both again.

Python 3.9 or newer, no packages. Variables: MONITORLY_URL and MONITORLY_TOKEN.
"""

import json
import os
import time
import urllib.error
import urllib.parse
import urllib.request

URL = os.environ["MONITORLY_URL"].rstrip("/")
TOKEN = os.environ["MONITORLY_TOKEN"]


class ApiError(Exception):
    def __init__(self, status, error):
        super().__init__(f"{status} {error.get('code')}: {error.get('message')}")
        self.status = status
        self.code = error.get("code")
        self.fields = error.get("fields", {})


def call(method, path, body=None):
    data = None if body is None else json.dumps(body).encode()
    headers = {"Authorization": f"Bearer {TOKEN}"}
    if data is not None:
        headers["Content-Type"] = "application/json"
    for attempt in range(3):
        request = urllib.request.Request(f"{URL}/api/v1{path}", data, headers, method=method)
        try:
            with urllib.request.urlopen(request, timeout=30) as response:
                text = response.read()
                return json.loads(text) if text else None
        except urllib.error.HTTPError as e:
            text = e.read()
            if e.code == 429 and attempt < 2:
                time.sleep(int(e.headers.get("Retry-After", "1")))
                continue
            try:
                error = json.loads(text)["error"]
            except (ValueError, KeyError, TypeError):
                error = {"code": "unknown", "message": text.decode(errors="replace")[:200]}
            raise ApiError(e.code, error) from None


def every(path):
    """All entries of a list, page by page."""
    cursor = ""
    while cursor is not None:
        query = urllib.parse.urlencode({"limit": 200, **({"cursor": cursor} if cursor else {})})
        page = call("GET", f"{path}?{query}")
        yield from page["data"]
        cursor = page["next_cursor"]


def main():
    # A token belongs to one organisation.
    org = "/orgs/" + call("GET", "/me")["organisations"][0]["id"]

    created = call("POST", f"{org}/monitors", {
        "name": "API example",
        "spec": {"type": "http", "url": "https://example.com"},
        "settings": {"interval_secs": 300},
    })
    monitor = created["monitor"]["id"]
    print("Created", monitor)
    try:
        # The first check runs at once.
        for _ in range(30):
            state = call("GET", f"{org}/monitors/{monitor}")
            if state["last_check_at"] is not None:
                break
            time.sleep(1)
        print("Status:", state["status"])

        day = call("GET", f"{org}/monitors/{monitor}/uptime")["1"]
        print("Uptime in the last 24 hours:", day["uptime_pct"], "%")
        print("Average response time:", day["avg_ms"], "ms")

        incident = call("POST", f"{org}/incidents", {
            "title": "API example",
            "message": "Opened by a program.",
            "severity": "minor",
            "monitor_ids": [monitor],
        })["id"]
        print("Opened", incident)
        call("POST", f"{org}/incidents/{incident}/updates", {"status": "resolved", "message": "All good."})
        call("DELETE", f"{org}/incidents/{incident}")
    finally:
        call("DELETE", f"{org}/monitors/{monitor}")
    print("Removed the monitor and the incident")

    names = [m["name"] for m in every(f"{org}/monitors")]
    print(len(names), "other monitors")


if __name__ == "__main__":
    main()
