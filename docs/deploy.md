# VPS deployment

This is a host-Nginx deployment for a Linux VPS. PostgreSQL and Redis run on the VPS; Compose runs only the Keelwatch
app. The proposed public address is `keelwatch.imyourz.com`, proxied through Cloudflare.

Do not copy secrets into the repository or a shell command. Generate server secrets on the VPS, keep `/opt/apps/keelwatch/.env`
root-only, and enter SMTP credentials there without putting them in shell history.

## 1. Prepare the host and private app directory

Install Docker Engine with Compose v2, PostgreSQL, Redis 6.2 or newer, nginx, `curl`, and `openssl`. Use a dedicated
Redis instance for Keelwatch; do not share a writable Redis with another app. A Redis database number is not an access
control boundary. Follow the official [Docker Engine installation guide](https://docs.docker.com/engine/install/) for
the VPS distribution and the [Compose file reference](https://docs.docker.com/reference/compose-file/).

From the release checkout root, create the app directory, copy the Compose file, and create a protected env file:

```bash
sudo install -d -m 700 /opt/apps/keelwatch
sudo install -m 644 deploy/compose.yaml /opt/apps/keelwatch/compose.yaml
sudo install -m 600 /dev/null /opt/apps/keelwatch/.env
```

Generate two independent values on the VPS and paste them into `JWT_SECRET` and `DB_PASS` in the env file:

```bash
openssl rand -hex 32
openssl rand -hex 32
sudoedit /opt/apps/keelwatch/.env
```

Use this shape, replacing `<owner>` with the GHCR namespace and choosing an immutable version tag or digest from the
published release. This repository's CI builds the image with `push: false`; a separate release process must publish it.
If the package is private, authenticate Docker on the VPS without putting a registry token in a command argument.

```dotenv
KEELWATCH_IMAGE=ghcr.io/<owner>/keelwatch:vX.Y.Z
APP_NAME=keelwatch
APP_ENV=production
HOST=0.0.0.0
PORT=8090
JWT_SECRET=<first generated hex value>
DB_HOST=172.30.250.1
DB_PORT=5432
DB_USERNAME=keelwatch
DB_PASS=<second generated hex value>
DB_NAME=keelwatch
DB_SSLMODE=disable
REDIS_HOST=172.30.250.1
REDIS_PORT=6387
REDIS_DB=0
REGISTRATION_ENABLED=false
REGISTER_OTP_ENABLED=false
SMTP_HOST=smtp.example.net
SMTP_PORT=587
SMTP_FROM='Keelwatch <no-reply@example.com>'
SMTP_TLS=starttls
PASSWORD_RESET_URL=https://keelwatch.imyourz.com/reset-password
WEB_ORIGIN=https://keelwatch.imyourz.com
TRUSTED_PROXIES=172.30.250.1
```

Use an SMTP provider other than service-sender. Add `SMTP_USERNAME` and `SMTP_PASSWORD` only when the provider requires
them, and set both. Do not set `DATABASE_URL` or `REDIS_URL` in this example. Keep the version tag immutable for the
release, or set `KEELWATCH_IMAGE` to a GHCR digest instead. Do not use `latest`.

Check the directory and validate Compose without printing env values:

```bash
sudo stat -c '%a %n' /opt/apps/keelwatch/.env
sudo docker compose --project-directory /opt/apps/keelwatch -f /opt/apps/keelwatch/compose.yaml config --quiet
```

The env file should show mode `600`, and Compose should exit successfully.

## 2. Create the fixed Docker bridge

The app reaches host services at the bridge gateway `172.30.250.1`. The same address is the source nginx presents to the
app for requests forwarded through the published loopback port. The Compose file creates network `keelwatch` with subnet
`172.30.250.0/24` and gateway `172.30.250.1`.

Pull the pinned image and create the stopped app container. This creates the bridge without starting the app:

```bash
sudo docker compose --project-directory /opt/apps/keelwatch -f /opt/apps/keelwatch/compose.yaml pull app
sudo docker compose --project-directory /opt/apps/keelwatch -f /opt/apps/keelwatch/compose.yaml create app
sudo docker network inspect keelwatch --format '{{(index .IPAM.Config 0).Subnet}} {{(index .IPAM.Config 0).Gateway}}'
```

The last command must print `172.30.250.0/24 172.30.250.1`. If that subnet overlaps a host route, choose a free subnet
and update the Compose network, PostgreSQL/Redis bind and allow rules, and `TRUSTED_PROXIES` together.

After a reboot, PostgreSQL and Redis can start before Docker creates this address. Redis then refuses to start, and
PostgreSQL runs without listening on the bridge. Let services bind to an address that does not exist yet:

```bash
echo 'net.ipv4.ip_nonlocal_bind = 1' | sudo tee /etc/sysctl.d/90-keelwatch.conf
sudo sysctl --system
```

Before going live, reboot the VPS once and repeat the checks in sections 3, 4 and 6.

## 3. Create the PostgreSQL database and role

Configure PostgreSQL to listen on `127.0.0.1` and `172.30.250.1`, not on wildcard addresses. Add this rule to
`pg_hba.conf`:

```text
host keelwatch keelwatch 172.30.250.0/24 scram-sha-256
```

Restart PostgreSQL, then create a dedicated login and database. `\password` prompts for the password; enter the second
generated value without adding it to the SQL command or shell history.

```text
sudo -u postgres psql
CREATE ROLE keelwatch LOGIN;
\password keelwatch
CREATE DATABASE keelwatch OWNER keelwatch;
\q
```

Check a TCP login through the bridge address. `psql` will prompt for the password:

```bash
sudo -u postgres psql -h 172.30.250.1 -U keelwatch -d keelwatch -c 'select current_user, current_database();'
```

The result should be `keelwatch` for both values. Keep PostgreSQL port `5432` off public interfaces and allow the app
bridge subnet only.

## 4. Configure the dedicated Redis instance

Run a Keelwatch-only Redis instance on port `6387`, bound to loopback and the Docker gateway. Use settings equivalent to:

```text
bind 127.0.0.1 172.30.250.1
port 6387
protected-mode yes
maxmemory 256mb
maxmemory-policy noeviction
```

Do not point Keelwatch at another app's Redis. A writer can create a login session for any account, including the
superadmin. `noeviction` makes Redis reject writes at its memory limit instead of silently evicting session and rate-limit
keys. See Redis's [eviction policy documentation](https://redis.io/docs/latest/develop/reference/eviction/).

Check the running instance:

```bash
redis-cli -h 172.30.250.1 -p 6387 INFO server | grep '^redis_version:'
redis-cli -h 172.30.250.1 -p 6387 CONFIG GET maxmemory-policy
```

The version must be `6.2` or newer and the policy output must be `noeviction`. Keep this Redis port off public
interfaces and permit only the app bridge subnet.

## 5. Install nginx TLS and Cloudflare real-IP handling

Create the proxied DNS record for `keelwatch.imyourz.com`, use Cloudflare SSL/TLS mode **Full (strict)**, and install an
origin certificate at the paths used by `deploy/nginx.conf.example`. A Cloudflare Origin CA certificate is suitable
when Cloudflare is the only public TLS client. If using another certificate location, update both nginx paths.

Run the install command from the Keelwatch release checkout root. Copy the nginx example into the host's `http`-context
include directory, then test and reload:

```bash
sudo install -m 644 deploy/nginx.conf.example /etc/nginx/conf.d/keelwatch.conf
sudo nginx -t
sudo systemctl reload nginx
```

Allow inbound `80` and `443` only from Cloudflare's published ranges. The example trusts `CF-Connecting-IP` only when
the connection came from one of those ranges, then sends the restored address as a single `X-Forwarded-For` value to the
app. The app trusts only `172.30.250.1` in `TRUSTED_PROXIES`.

The configured ranges are a snapshot from [Cloudflare's official IP list](https://www.cloudflare.com/ips/) and its
[official IP API](https://api.cloudflare.com/client/v4/ips). Recheck both IPv4 and IPv6 lists there when changing the
example; update all `set_real_ip_from` lines, run `sudo nginx -t`, and reload nginx.

The `/api/` limit is 20 requests per second per restored client IP, with a burst of 60. Set `WEB_ORIGIN` to the exact
public HTTPS origin with no path. Do not cache `/api/` responses in a proxy: they include private account data and
browser sign-in sets a session cookie. The desktop app loads several
lists every 30 seconds, so this leaves room for a normal refresh. Excess requests get JSON in the API error shape with
code `too_many_requests`; the desktop displays “Terlalu banyak percobaan. Tunggu sebentar lalu coba lagi.” An HTML
429 page would be treated as an unreachable server.

The access log records `$uri`, not `$request` or `$request_uri`, and does not include `$args`, `$query_string`, or
`$http_referer`. It therefore omits `/reset-password` tokens in query strings and omits Referer values from requests
originating at that page. The HTTPS location for `/reset-password` discards its nginx error log because upstream
errors can quote the original query. Its status still appears in the access log.

## 6. Start Keelwatch and create the first admin

Start the app after PostgreSQL and Redis pass their checks:

```bash
sudo docker compose --project-directory /opt/apps/keelwatch -f /opt/apps/keelwatch/compose.yaml up -d app
sudo docker compose --project-directory /opt/apps/keelwatch -f /opt/apps/keelwatch/compose.yaml ps
curl -fsS http://127.0.0.1:18090/readyz
curl -fsS http://127.0.0.1:18090/workerz
```

The Compose health check checks that the image's PID 1 is alive; the runtime image has no curl. `/readyz` checks
PostgreSQL and Redis. `/workerz` checks recent worker progress and alert email delivery. The container MUST restart automatically with
`restart: always`: a worker loop failure ends the process, and Docker must restart the container.

Create the first superadmin inside the running container. The command has no password argument and prompts interactively:

```bash
sudo docker compose --project-directory /opt/apps/keelwatch -f /opt/apps/keelwatch/compose.yaml exec app /app/server create-superadmin admin@example.com 'Keelwatch Admin'
```

Sign in with the desktop app built for `https://keelwatch.imyourz.com`. Registration stays closed; invite other users
from **Pengguna**. Configure the desktop API origin as described in the [desktop guide](modules/desktop.md).

## 7. Check client IPs, internal listeners, and external health

Sign in through the public address and open **Akun → Sesi masuk**. The current session must show your own public IP.
This confirms Cloudflare's real-IP handling, nginx's forwarded header, and the bridge-gateway value in
`TRUSTED_PROXIES`.

On the VPS, inspect every listening TCP socket:

```bash
sudo ss -tlnp
```

Apart from SSH restricted by the host firewall to your management source, nginx should be the only service on public
`0.0.0.0` or `[::]` addresses. Bind unrelated internal services to `127.0.0.1`. PostgreSQL and the dedicated Redis
instance need the exception of `172.30.250.1` for the app, but must not bind to `0.0.0.0` or `[::]`. The app's published
port must remain `127.0.0.1:18090`.

Test that the VPS can reach its own Cloudflare-proxied public address:

```bash
curl -fsS https://keelwatch.imyourz.com/workerz
```

This must return HTTP 200. Keelwatch can probe the VPS's public address directly, so an internal service listening on a
wildcard address could be reachable past an outside firewall. Rebind such services before adding monitors.

Create an HTTP GET check for `https://keelwatch.imyourz.com/workerz` in an uptime service outside this VPS, expecting
HTTP 200. `/workerz` returns 503 when the worker has stopped progressing, or when alert email has failed for 15 minutes
while alerts are waiting. After you repair SMTP it can take up to an hour, until the next retry, to return to 200. Send this outside check's notification through a different channel than the Keelwatch SMTP account.

## 8. Send a real test alert

From the desktop app, create a temporary machine and a monitor for
`https://keelwatch.imyourz.com/api/auth/me`. That endpoint returns 401 without a bearer token, which Keelwatch counts as
a failed check. After two failures and the alert batching delay, confirm the down email arrives from the configured SMTP
account. Delete the test monitor and temporary machine after checking the email.

## Upgrade and rollback

Back up PostgreSQL before every upgrade. Keep the backup directory root-only:

```bash
set -euo pipefail
sudo install -d -m 700 /opt/apps/keelwatch/backups
BACKUP=/opt/apps/keelwatch/backups/pre-upgrade-$(date +%Y%m%d-%H%M%S).dump
sudo -u postgres pg_dump -Fc keelwatch | sudo tee "$BACKUP" >/dev/null
sudo pg_restore --list "$BACKUP" >/dev/null
printf 'Backup: %s\n' "$BACKUP"
```

Keep the printed backup path. The backup directory is root-only. Set `KEELWATCH_IMAGE` in
`/opt/apps/keelwatch/.env` to the new published version tag or digest, then pull and restart:

```bash
sudo docker compose --project-directory /opt/apps/keelwatch -f /opt/apps/keelwatch/compose.yaml pull app
sudo docker compose --project-directory /opt/apps/keelwatch -f /opt/apps/keelwatch/compose.yaml up -d --no-build app
curl -fsS http://127.0.0.1:18090/readyz
curl -fsS http://127.0.0.1:18090/workerz
```

If the new release fails, stop the app, set `KEELWATCH_IMAGE` back to the previous release in `.env`, and restore the
pre-upgrade database. Restoring discards database writes made after that backup. The rollback selects the newest
timestamped backup:

```bash
set -euo pipefail
BACKUP=$(sudo find /opt/apps/keelwatch/backups -maxdepth 1 -type f -name 'pre-upgrade-*.dump' -print | sort | tail -n 1)
test -n "$BACKUP"
sudo docker compose --project-directory /opt/apps/keelwatch -f /opt/apps/keelwatch/compose.yaml stop app
sudoedit /opt/apps/keelwatch/.env
sudo -u postgres dropdb keelwatch
sudo -u postgres createdb -O keelwatch keelwatch
sudo cat "$BACKUP" | sudo -u postgres pg_restore --exit-on-error --no-owner --role=keelwatch --dbname=keelwatch
sudo docker compose --project-directory /opt/apps/keelwatch -f /opt/apps/keelwatch/compose.yaml up -d --no-build app
curl -fsS http://127.0.0.1:18090/readyz
curl -fsS http://127.0.0.1:18090/workerz
```
