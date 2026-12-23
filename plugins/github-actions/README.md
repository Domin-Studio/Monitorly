# GitHub Actions

Reports the state of a workflow as a monitor. It looks at the most recent completed run and ignores runs that were cancelled or skipped.

| Result | When |
|---|---|
| Up | The run succeeded |
| Down | The run failed, timed out or could not start |
| Down | No completed run exists, or the last success is older than "Maximum age" |

"Maximum age" catches scheduled workflows that silently stopped, for example because GitHub disabled the schedule in an inactive repository.

If GitHub itself does not answer or refuses the token, the check reports an error with the reason.

## Rate limits

Without a token GitHub allows 60 requests per hour for each IP address. Use an interval of at least five minutes, or add a fine-grained token with read access to Actions.

## Permissions

- **Connect to api.github.com**
