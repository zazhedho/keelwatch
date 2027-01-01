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
| `GET /api/monitors/{id}/latency` | 200 | 400, 401, 404 |

Create requires `machine_id`, `name`, and `url`. Update requires `name` and `url`; it cannot change `machine_id`.
`expected_status` may be omitted or `null`, which accepts statuses from 200 through 399. An explicit expected status
must be from 100 through 599. Names are trimmed, required, and limited to 80 characters. Each account can have at most
50 monitors; an insert over the limit returns `409` with code `limit_reached`. A machine owned by another account
returns `404` with message `Server not found`.

States are `pending`, `up`, and `down`. Lists can filter by machine and state. They order active monitors as down,
pending, then up, and put paused monitors last; names sort alphabetically within each group. List items include
`uptime_24h`. Detail responses also include `uptime.day`, `uptime.week`, and `uptime.month`, percentages from 0 to 100.
Each monitor response includes `observed_at`, the PostgreSQL time of the query.
An unknown state filter returns `400`. Unknown checks do not enter the uptime denominator. A window with no up or down
checks returns `null`. Checks and incidents are paginated newest first.

Every monitor includes `history`, a 24-element array of hourly statuses, oldest first. A bucket is `down` if it
contains a down check, otherwise `up` if it contains an up check, otherwise `unknown` if it contains an unknown check.
A bucket without checks is `none`. Historical checks still appear after a monitor is paused. The open incident supplies
`down_error_kind` and `down_status_code`. If there is no open incident, both fields are `null`.

The latency response has an `observed_at` timestamp and exactly 96 `points`, oldest first. Each point has
`started_at`, the rounded mean `latency_ms` of up checks with latency, and a `down` flag that is true when
at least one down check occurred. An empty point has `latency_ms: null` and `down: false`. For both history
and latency, each bucket starts inclusively and the last bucket includes `observed_at`. Checks after
`observed_at` are excluded.

Pausing prevents scheduled checks. Resuming or changing check settings schedules a check as soon as ten seconds have
elapsed since the last claim. Changing the URL or expected status also resets the state to pending. Name-only changes
keep the current state and schedule. Pausing
or changing check settings while down closes the open incident without creating an alert. Deleting a monitor removes
its checks, incidents, and alerts.

URLs are returned only to the monitor's owner. They may contain tokens, so errors and logs omit monitor URLs, response
bodies, and headers.

## Monitor probing

`domain::monitor` defines probe outcomes, error codes, and the `Prober` and `Connectivity` traits.
`infra::monitor` provides `HttpProber`, `HttpConnectivity`, and the public address policy.

The prober accepts HTTP and HTTPS URLs up to 2,048 characters, without credentials. It normalizes URLs,
removes fragments, and rejects single-label DNS names, localhost names, and special IP addresses. IPv6 permits only `2000::/3`,
excluding `2001::/23`, `2001:db8::/32`, `2002::/16`, and `3fff::/20`.

Each connection uses only DNS answers that pass the address policy. Literal hosts receive the same check.
Probes send GET with `User-Agent: Keelwatch`, disable proxies and redirects, and share a ten-second deadline
across DNS, connection, TLS, and response headers. Connections are not kept idle. Response bodies are not read.

Status 200–399 means up unless an exact expected status is supplied. Results contain only the outcome,
status code, and latency. Failures use `dns`, `connect`, `tls`, `timeout`, `status`, or `blocked_address`;
only the first four indicate a network failure. URLs, response headers, and bodies are not logged or returned
in probe errors.

Connectivity checks probe two public URLs concurrently with five-second deadlines. Any HTTP status from
either URL means online. Concurrent callers share measurements for up to ten seconds. A cached positive response
must be newer than the failed probe's start. The worker checks connectivity after `dns`, `connect`, `tls`, or
`timeout` failures. It logs each offline transition once per instance and rechecks every ten seconds during the outage.
`CONNECTIVITY_URLS` selects exactly two public HTTP or HTTPS URLs; its defaults are
`https://www.gstatic.com/generate_204` and `https://cp.cloudflare.com/generate_204`. Relaxed address policies
exist only in unit tests.

## Scheduling and incidents

`PgScheduleRepository` claims due monitors with PostgreSQL row locks. Each claim advances the next check to
60 seconds after the claim. Concurrent claimers skip locked monitors. After downtime, an overdue monitor
is claimed once and starts a new 60-second interval. A scheduled time more than 65 seconds ahead is also
claimable after a backward clock correction. The recovery claim invalidates earlier claims. Paused monitors and
monitors whose owners have been deleted are skipped.

Results are recorded if the monitor still exists, is unpaused, and its revision matches the claim. Changing
the URL or expected status, pausing, or resuming invalidates earlier claims. The worker records the database's
claim time as the check time. Results dated at or before the last recorded check time are dropped, unless that
recorded time is more than a minute ahead of the database clock. Results dated more than a minute ahead of that
clock are also dropped. Refusals log the monitor
ID. Each accepted result stores a check and updates the last check time and latency.

Two consecutive failures put a monitor in the down state and open an incident dated to the first failure.
A failure more than five minutes after the first one starts a new streak for a monitor without an open incident.
Unknown results preserve the state and streak. One success recovers a down monitor and closes
its incident. A check, its state update, and any incident
and alert changes commit together. New alerts become eligible after 60 seconds. The repository deletes checks
older than 30 days in batches of 10,000. Each server instance claims no more checks than its available slots.
`CHECK_CONCURRENCY` sets that limit and defaults to 200, with a minimum of 1. Checks run every second; history
pruning runs at startup and then hourly. `/workerz` returns 200 when this instance has successfully polled for
check claims in the last three minutes and alert delivery is healthy. It returns 503 otherwise. Both statuses
use the existing response body without diagnostic details.

## Alert email delivery

Alerts are queued with the incident transaction. The oldest waiting alert becomes eligible after 60 seconds. A claim
selects one active owner and groups that owner's eligible alerts with their never-tried alerts. Claims use a PostgreSQL
transaction advisory lock so concurrent workers cannot split one owner's batch. SMTP sending happens after the claim
commits.

Each claim increments attempts and schedules a retry after 2, 4, 8, 16, or 32 minutes, then every 60 minutes. Alerts
older than 24 hours are marked failed, including alerts for deleted accounts. Retry times beyond the longest
backoff are eligible after a backward clock correction. The mail loop expires old alerts and
drains due owner batches every five seconds. A successful send marks every alert in the batch sent. If a down alert and
its recovery share a batch, the email has one recovery line while both queue rows are marked sent.

Messages are plain text in the owner's [account language](settings.md), with English as the default. They include
machine and monitor names, the failure reason, and WIB timestamps. Recovery messages include downtime. Control characters are removed from names, and monitor URLs are never included.
SMTP uses `SMTP_HOST`, `SMTP_PORT`, `SMTP_FROM`, `SMTP_TLS`, and paired `SMTP_USERNAME`/`SMTP_PASSWORD` settings.
Individual SMTP requests time out after 10 seconds. A whole send is bounded at 30 seconds.

Connection, TLS, authentication, and timeout errors start a per-instance alert delivery failure period. After
15 minutes of unresolved failure with mail waiting, `/workerz` returns 503 and the worker logs the change once.
Recipient rejection and an idle queue do not start a failure period. A successful send, a rejected recipient or an empty queue clears
the period and logs recovery if the worker had marked delivery unhealthy.
