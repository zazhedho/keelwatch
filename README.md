# Keelwatch

Keelwatch checks public HTTP and HTTPS services once a minute. It keeps check and incident history and emails the
service owner when a monitor goes down or recovers. Accounts are invite-only. The server is Rust; the desktop app is
React inside Tauri, and `web/` is the browser version of the same interface.

Stage 1 monitors endpoints only. It does not connect to customer servers or change their configuration.

## Run locally

Install stable Rust from [`rust-toolchain.toml`](rust-toolchain.toml), Docker, `jq`, and Node `26.15.1` from
[`desktop/.nvmrc`](desktop/.nvmrc) and [`web/.nvmrc`](web/.nvmrc).

Copy the example configuration, generate a JWT secret, and paste it into `JWT_SECRET` in `.env`:

```bash
cp .env.example .env
openssl rand -hex 32
```

Start local PostgreSQL, Redis, and Mailpit, apply migrations, create the first administrator, and run the server:

```bash
make services-up
make migrate
make create-superadmin EMAIL=admin@example.test NAME='Keelwatch Admin'
make run
```

`make create-superadmin` asks for the password without displaying it. Check the server from another terminal:

```bash
curl -fsS http://localhost:8090/healthcheck
```

The desktop app uses that local API by default. In another terminal:

```bash
cd desktop
npm ci
npm run tauri dev
```

For the browser interface, start the web development server in another terminal. It proxies API and password-reset
requests to the local server. Set `WEB_ORIGIN=http://localhost:1420` in `.env` and restart the server, then start Vite:

```bash
cd web
npm ci --ignore-scripts
npm run dev
```

## Invite people and manage your account

Sign in with the first administrator, open **Settings**, then choose **Users** and **Invite user** with a name and email address.
Keelwatch creates the account and requests a password-reset email. The app says the email was requested, not delivered;
use **Resend** if needed.

Open **My account** in Settings to change your [language](docs/modules/settings.md) or password and manage active
sessions. English is the default. Registration is closed by default. See [authentication and access](docs/modules/auth.md) for server configuration and permissions.

## Production configuration

Use a dedicated PostgreSQL database and Redis instance, plus an SMTP provider outside service-sender. Set the reset page
to the public address.

See [VPS deployment](docs/deploy.md) for the fixed Docker bridge, Cloudflare real-IP trust, TLS, rate limits, backups,
and rollback.

## Settings and responses

`.env.example` lists every setting and the local Compose defaults. Environment values override values from `.env`.
Set either `DATABASE_URL` or the `DB_*` fields, and either `REDIS_URL` or `REDIS_HOST`; a URL takes precedence over its
individual fields. Redis must be version 6.2 or newer. The server requires PostgreSQL and Redis at startup. If either
becomes unavailable, `/readyz` and signed-in routes return 503.

`JWT_SECRET` must have at least 32 characters. `SMTP_HOST`, `SMTP_FROM`, and `PASSWORD_RESET_URL` are required even when
registration is closed. Browser sign-in requires `WEB_ORIGIN`; `WEB_DIR` is required only when Keelwatch serves the web
page itself. See the [web guide](docs/modules/web.md).
Registration defaults to closed. To open it, set `REGISTRATION_ENABLED=true` and
`REGISTER_OTP_ENABLED=false`. SMTP credentials are optional and must be set as a pair. The SMTP port defaults to 587 and
TLS defaults to `starttls`; local `.env.example` selects Mailpit and `none` for development.

`TRUSTED_PROXIES` lists only reverse proxies you operate. The server uses `X-Forwarded-For` only when the direct
connection comes from one of those addresses. `CHECK_CONCURRENCY` defaults to 200. `CONNECTIVITY_URLS` must contain two
public HTTP or HTTPS URLs; the server checks them after a monitor fails with a network error.

`/healthcheck`, `/readyz`, and `/workerz` are public. Project API routes require a signed-in account. Responses use this
shape:

```json
{"log_id":"…","code":200,"status":true,"message":"success","data":{}}
```

Errors use `status: false` and an `error` array with a code, message, and optional field. `log_id` matches the
`X-Request-Id` response header. List responses add `total_data`, `total_pages`, `current_page`, `next_page`, `prev_page`,
and `limit`.

## Known limits

- One VPS is one point of failure. If it is down, Keelwatch and its email alerts are down too.
- Stage 1 cannot watch a service reachable only from inside the VPS. Private and loopback targets are blocked.
- PAC proxies and the system proxy bypass list are unsupported by the desktop app.
- If a token-refresh reply is lost after the server rotates the token, sign in again.
- The desktop app is supported on macOS Apple Silicon and uses an ad-hoc signature. macOS may ask for approval on first
  launch or Keychain access after an update.

## Repository and checks

```text
crates/domain/       rules and service interfaces
crates/infra/        PostgreSQL, Redis, SMTP, and HTTP implementations
crates/api/          routes and response shapes
crates/server/       configuration, startup, and worker
desktop/src/         React interface
desktop/src-tauri/   Tauri commands and API client; separate Cargo workspace
web/                 browser React interface
docs/modules/        module and desktop guides
docs/postman/        Postman collection
deploy/              VPS Compose and nginx examples
```

The server dependency direction is `server → api → domain` and `server → infra → domain`. The `api` and `infra` crates
do not depend on each other. Modules do not import each other; `server` wires the services together.

- `make lint` checks the server workspace.
- `make test` starts PostgreSQL, Redis, and Mailpit, then runs server tests.
- `make test-unit` runs tests that need neither PostgreSQL nor Redis.
- `make sqlx-check` checks SQLx metadata.
- `make desktop-check` checks desktop Rust, dependency policy, TypeScript, and React tests. Run `npm ci` in `desktop`
  first.

See the [desktop guide](docs/modules/desktop.md), [machine module](docs/modules/machine.md), [monitor module](docs/modules/monitor.md),
the [web guide](docs/modules/web.md), and [Postman collection](docs/postman/keelwatch.postman_collection.json).
