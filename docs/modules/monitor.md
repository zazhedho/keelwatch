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
concurrent callers. The worker asks for this result only after `dns`, `connect`, `tls`, or `timeout` failures.
`CONNECTIVITY_URLS` selects exactly two public HTTP or HTTPS URLs; its defaults are
`https://www.gstatic.com/generate_204` and `https://cp.cloudflare.com/generate_204`. Relaxed address policies
exist only in unit tests.

## Scheduling and incidents

`PgScheduleRepository` claims due monitors with PostgreSQL row locks. Each claim advances the next check to
60 seconds after the claim. Concurrent claimers skip locked monitors. After downtime, an overdue monitor
is claimed once and starts a new 60-second interval. Paused monitors and monitors whose owners have been
deleted are skipped.

Results are recorded if the monitor still exists, is unpaused, and its revision matches the claim. Changing
the URL or expected status, pausing, or resuming invalidates earlier claims. Results whose probes started at
or before the last recorded check time are dropped. Each accepted result stores a check and updates the last
check time and latency. Unknown results keep the current state and failure streak.

Two consecutive failures put a monitor in the down state and open an incident dated to the first failure.
One success recovers a down monitor and closes its incident. A check, its state update, and any incident
and alert changes commit together. New alerts become eligible after 60 seconds. The repository deletes checks
older than 30 days in batches of 10,000. Each server instance claims no more checks than its available slots.
`CHECK_CONCURRENCY` sets that limit and defaults to 200, with a minimum of 1. Checks run every second; history
pruning runs at startup and then hourly. `/workerz` returns 200 after a successful check claim in the last three
minutes and 503 otherwise.

## Alert email delivery

Alerts are queued with the incident transaction. The oldest waiting alert becomes eligible after 60 seconds. A claim
selects one active owner and groups that owner's eligible alerts with their never-tried alerts. Claims use a PostgreSQL
transaction advisory lock so concurrent workers cannot split one owner's batch. SMTP sending happens after the claim
commits.

Each claim increments attempts and schedules a retry after 2, 4, 8, 16, or 32 minutes, then every 60 minutes. Alerts
older than 24 hours are marked failed, including alerts for deleted accounts. The mail loop expires old alerts and
drains due owner batches every five seconds. A successful send marks every alert in the batch sent. If a down alert and
its recovery share a batch, the email has one recovery line while both queue rows are marked sent.

Messages are plain text in Indonesian. They include machine and monitor names, the failure reason, and WIB timestamps;
recovery messages include downtime. Control characters are removed from names, and monitor URLs are never included.
SMTP uses `SMTP_HOST`, `SMTP_PORT`, `SMTP_FROM`, `SMTP_TLS`, and paired `SMTP_USERNAME`/`SMTP_PASSWORD` settings.
Individual SMTP requests time out after 10 seconds. A whole send is bounded at 30 seconds.
