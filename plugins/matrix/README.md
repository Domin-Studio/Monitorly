# Matrix

Sends notifications to a room on any Matrix homeserver.

## Set up

1. Create an account for Monitorly on your homeserver and invite it to the room. Accept the invitation once while signed in as that account.
2. Copy the account's access token. In Element: All settings, Help & About, Access token.
3. In Monitorly, add a notification channel of the type Matrix. Enter the homeserver, the room ID (it starts with `!`) and the token.
4. Send a test notification.

Messages are not encrypted, so the plugin cannot post readable messages to rooms that enforce encryption.

## Permissions

- **Connect to any website**: the homeserver is your choice, so its address is not known in advance.
- **Reach your private network**: only needed when the homeserver has a private address. You can leave it off otherwise.
