# Slack status

Adds Slack to the provider list. Incidents, notices and maintenance come from the official [Slack Status API](https://docs.slack.dev/reference/slack-status-api/) and are kept for 30 days after they are resolved.

| Slack type | Shown as |
|---|---|
| Outage | Incident, critical |
| Incident | Incident, major |
| Notice | Incident, minor |
| Maintenance | Maintenance |

## Permissions

- **Connect to slack-status.com**
