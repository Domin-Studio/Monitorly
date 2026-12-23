# HTTP sign-in

Checks usernames and passwords against an endpoint you run. Use it to connect Monitorly to an existing user database or directory without exposing that system.

## The endpoint

Monitorly sends:

```http
POST /verify HTTP/1.1
Authorization: Bearer <shared secret>
Content-Type: application/json

{"username": "ada", "password": "correct horse"}
```

Answer with status 200 and the account when the credentials are right:

```json
{"id": "42", "email": "ada@example.com", "name": "Ada Lovelace"}
```

- `id` must never change or be reused. Monitorly links accounts by it.
- `email` is required; `name` is optional.
- Answer 401, 403 or 404 to refuse. Any other status is treated as a fault of the endpoint, and nobody is signed in.

Compare the shared secret in constant time, and limit the number of attempts per username.

## Permissions

- **Check sign-in credentials**: the plugin receives what people type into the sign-in form when they choose this provider.
- **Connect to any website**: you choose the endpoint.
- **Reach your private network**: only needed for an endpoint with a private address.
