# Monitor probing

# Monitors

A monitor checks one URL on a server owned by the signed-in account. Every operation uses that account as `owner_id`,
including requests from a superadmin. A different account receives `404` for a monitor it does not own.

| Route | Success | Errors |
|---|---:|---|
| `POST /api/monitors` | 201 | 400, 401, 404, 409 |
| `GET /api/monitors?page=&limit=&machine_id=&state=` | 200 | 400, 401 |
| `GET /api/monitors/{id}` | 200 | 400, 401, 404 |
| `PUT /api/monitors/{id}` | 200 | 400, 401, 404 |
| `DELETE /api/monitors/{id}` | 200 without `data` | 400, 401, 404 |
| `POST /api/monitors/{id}/pause` | 200 | 400, 401, 404 |
| `POST /api/monitors/{id}/resume` | 200 | 400, 401, 404 |
| `GET /api/monitors/{id}/checks?page=&limit=` | 200 | 400, 401, 404 |
| `GET /api/monitors/{id}/incidents?page=&limit=` | 200 | 400, 401, 404 |

Create requires `machine_id`, `name`, and `url`. Update requires `name` and `url`; it cannot change `machine_id`.
`expected_status` may be omitted or `null`, which accepts statuses from 200 through 399. An explicit expected status
must be from 100 through 599. Names are trimmed, required, and limited to 80 characters. Each account can have at most
50 monitors; an insert over the limit returns `409` with code `limit_reached`. A machine owned by another account
returns `404` with message `Server not found`.

States are `pending`, `up`, and `down`. Lists can filter by machine and state. They order active monitors as down,
pending, then up, and put paused monitors last; names sort alphabetically within each group. List items include
`uptime_24h`. Detail responses also include `uptime.day`, `uptime.week`, and `uptime.month`, percentages from 0 to 100.
An unknown state filter returns `400`. Unknown checks do not enter the uptime denominator. A window with no up or down
checks returns `null`. Checks and incidents are paginated newest first.

Pausing prevents scheduled checks. Resuming schedules a check immediately. Changing the URL or expected status resets
the state to pending and schedules a check immediately. Name-only changes keep the current state and schedule. Pausing
or changing check settings while down closes the open incident without creating an alert. Deleting a monitor removes
its checks, incidents, and alerts.

URLs are returned only to the monitor's owner. They may contain tokens, so errors and logs omit monitor URLs, response
bodies, and headers.

## Monitor probing

`domain::monitor` defines probe outcomes, error codes, and the `Prober` and `Connectivity` traits.
`infra::monitor` provides `HttpProber`, `HttpConnectivity`, and the public address policy.

The prober accepts HTTP and HTTPS URLs up to 2,048 characters, without credentials. It normalizes URLs,
removes fragments, and rejects localhost names and special IP addresses. IPv6 permits only `2000::/3`,
excluding `2001::/23`, `2001:db8::/32`, `2002::/16`, and `3fff::/20`.

Each connection uses only DNS answers that pass the address policy. Literal hosts receive the same check.
Probes send GET with `User-Agent: Keelwatch`, disable proxies and redirects, and share a ten-second deadline
across DNS, connection, TLS, and response headers. Connections are not kept idle. Response bodies are not read.

Status 200–399 means up unless an exact expected status is supplied. Results contain only the outcome,
status code, and latency. Failures use `dns`, `connect`, `tls`, `timeout`, `status`, or `blocked_address`;
only the first four indicate a network failure. URLs, response headers, and bodies are not logged or returned
in probe errors.

Connectivity checks probe two public URLs concurrently with five-second deadlines. Any HTTP status from
either URL means online. A mutex shares both positive and negative results for ten seconds, including
concurrent callers. Relaxed address policies exist only in unit tests.

The scheduler, worker, alert delivery, and email are handled in later stages.
