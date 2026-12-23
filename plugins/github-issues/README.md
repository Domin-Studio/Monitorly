# GitHub Issues

Adds two steps to automations.

**Create GitHub issue** opens an issue. With a key, repeated problems do not pile up: while the issue for that key is open, a comment is added to it. Once it has been closed, the next problem opens a new one.

**Close GitHub issue** closes the issue that was opened with the same key.

## Set up

1. Create a [fine-grained token](https://github.com/settings/personal-access-tokens/new) for the repository with read and write access to Issues.
2. Enter it in the plugin settings together with the default repository.
3. Create an automation for "monitor down" with the step Create GitHub issue:
   - Title: `{{event.title}}`
   - Description: `{{event.message}}`
   - Key: `{{event.monitor.id}}`
4. Create another for "monitor up" with the step Close GitHub issue and the same key.

Every organisation on this Monitorly instance that can edit automations uses the same token.

## Permissions

- **Connect to api.github.com**
- **Store data**: remembers which issue belongs to which key.
