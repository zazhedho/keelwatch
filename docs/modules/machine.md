# Machine

A machine is a server owned by one account. Every operation uses the signed-in account as its owner, including requests
from a superadmin. A different account receives `404` for a machine it does not own.

| Route | Success | Errors |
|---|---:|---|
| `POST /api/machines` | 201 | 400, 401, 409 |
| `GET /api/machines?page=&limit=` | 200 | 400, 401 |
| `GET /api/machines/{id}` | 200 | 400, 401, 404 |
| `PUT /api/machines/{id}` | 200, replaces name and note | 400, 401, 404 |
| `DELETE /api/machines/{id}` | 200 without `data` | 400, 401, 404 |

`name` and `note` are required in requests; `note` may be empty. Unknown fields are rejected.

| Field | Rule |
|---|---|
| `name` | 1–80 characters; trimmed; no NUL characters |
| `note` | 0–500 characters; no NUL characters |

Each account can create at most 20 machines. The 21st create returns `409` with code `limit_reached` and message
`You can have at most 20 servers`. Lists are ordered by name, then id. Monitor counts include active up, down, and
pending monitors; paused monitors count only under `paused`.

```bash
curl -sS localhost:8090/api/machines -H 'content-type: application/json' \
  -H "authorization: Bearer $ACCESS_TOKEN" \
  -d '{"name":"Primary server","note":"Production API"}'
```
