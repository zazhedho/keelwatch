# Monitor probing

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

Server scheduling, persistence, and API routes are added separately.
