#!/bin/sh
# Runs a command and reports its start and its result to a heartbeat monitor.
#
#   heartbeat.sh /usr/local/bin/backup --full
#
# Needs curl, and openssl for signed reports. Works in Bash and in every POSIX shell.
# Variables: MONITORLY_URL, MONITORLY_MONITOR, MONITORLY_HEARTBEAT_TOKEN and, for signed reports,
# MONITORLY_HEARTBEAT_SECRET. The exit code is the one of the command. When a report cannot be
# delivered, the command still runs and only a warning is printed.

report() { # report EVENT BODY
    # The headers go through standard input, so that the token does not show up in the process list.
    {
        echo "Authorization: Bearer ${MONITORLY_HEARTBEAT_TOKEN:-}"
        echo "Content-Type: application/json"
        if [ -n "${MONITORLY_HEARTBEAT_SECRET:-}" ]; then
            timestamp="$(date +%s)000"
            # Here the secret is visible in the process list for a moment.
            signature=$(printf '%s.%s' "$timestamp" "$2" |
                openssl dgst -sha256 -hmac "$MONITORLY_HEARTBEAT_SECRET" | sed 's/^.*= *//')
            echo "X-Monitorly-Timestamp: $timestamp"
            echo "X-Monitorly-Signature: v1=$signature"
        fi
    } | curl --fail --silent --show-error --max-time 10 --retry 3 --retry-connrefused --output /dev/null \
        --header @- --data-binary "$2" \
        "${MONITORLY_URL:-}/api/v1/heartbeat/${MONITORLY_MONITOR:-}/$1" ||
        echo "heartbeat.sh: the $1 report was not delivered" >&2
}

if [ $# -eq 0 ]; then
    echo "usage: heartbeat.sh COMMAND [ARGUMENTS]" >&2
    exit 2
fi

report start '{}'
"$@"
code=$?
# An exit code other than 0 counts as a failure.
report success "{\"exit_code\":$code}"
exit "$code"
