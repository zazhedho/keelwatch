# Account settings

A signed-in account can read and change its own language setting.

| Route | Success | Errors |
|---|---:|---|
| `GET /api/settings` | 200 | 401 |
| `PUT /api/settings` | 200 | 400, 401 |

Both routes return `data: {"language":"en"}` or `data: {"language":"id"}`. The default is `en` until the
account saves a setting. Send `{"language":"id"}` to select Indonesian or `{"language":"en"}` to select English.
An omitted field returns `required`. Other values, including `null`, return `invalid_format` on `language`.

The language applies to the signed-in app and to alert, invitation, and password reset emails. API codes and messages
remain in English. Names and notes keep their original wording.
