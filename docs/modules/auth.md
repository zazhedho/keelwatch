# Authentication and access

The server hosts [authkit](https://github.com/zazhedho/authkit-rs#readme) for authentication, sessions and role-based
permissions. The library does not read environment variables. The host parses configuration, connects PostgreSQL and
Redis, runs authkit migrations before project migrations, and gives authkit an SMTP mailer. See authkit's
README for token rules, payloads, error envelopes and guard behavior.

## Host configuration

| Variables | Purpose |
|---|---|
| `APP_NAME` | Required. Names the service in emails and separates its tokens and Redis keys from other services. |
| `JWT_SECRET` | Required signing secret; at least 32 characters. |
| `REGISTRATION_ENABLED`, `REGISTER_OTP_ENABLED` | Registration defaults to `false`; OTP defaults to `true` but email OTP is disabled. Set registration to `true` and OTP to `false` to open registration. Setting both to `true` is a startup error. |
| `PASSWORD_RESET_URL` | Required frontend URL used in reset messages. |
| `WEB_ORIGIN` | Optional exact browser app origin; enables cookie-based browser sign-in. Production must use the HTTPS origin with no path. |
| `SMTP_HOST`, `SMTP_FROM` | Required SMTP server and sender address. Compose uses Mailpit on `127.0.0.1:11026` for local development. |
| `SMTP_PORT`, `SMTP_TLS` | Optional SMTP settings; default to port `587` and `starttls`. |
| `SMTP_USERNAME`, `SMTP_PASSWORD` | Optional SMTP credentials; set both or leave both empty. |
| `TRUSTED_PROXIES` | Comma-separated proxy IPs or CIDRs used for client IP rate limits. |
| `REDIS_URL` or `REDIS_HOST` | Redis 6.2 or newer is required for sessions, limits, OTP and reset tokens. |

SMTP credentials must be set together. Use TLS when credentials connect to a non-loopback host. Never log passwords,
tokens, OTPs, reset links or connection URLs. If Redis is unavailable, protected routes and `/readyz` return 503.

## Commands

| Command | Purpose |
|---|---|
| `make services-up` | Start PostgreSQL, Redis and Mailpit. |
| `make migrate` | Run authkit migrations, then project migrations. |
| `make create-superadmin EMAIL=... NAME=...` | Create the first superadmin; enter its password on stdin. |
| `make set-password EMAIL=...` | Set a user's password and revoke its sessions. |
| `make run` | Start the HTTP service. |
| `make test` | Run tests, including the Mailpit OTP flow. |
| `make sqlx-prepare` / `make sqlx-check` | Refresh or verify SQLx metadata after both migration sets run. |

The first superadmin is created by `make create-superadmin`. Create roles through the API. Define permissions only in
project migrations, then grant them to roles through the role API as a superadmin.

## Routes

Authentication API routes use the `/api` prefix. Machine routes require a signed-in account.

| Method and route | Access |
|---|---|
| `POST /api/auth/register/otp` | Public; enabled with OTP registration. |
| `POST /api/auth/register` | Public; registration must be enabled. |
| `POST /api/auth/login` | Public. |
| `POST /api/auth/web/login` | Public; signs the browser in with an `HttpOnly` cookie. |
| `POST /api/auth/refresh` | Public; requires a refresh token. |
| `POST /api/auth/password/forgot` | Public; requires a configured mailer. |
| `POST /api/auth/password/reset` | Public; requires a configured mailer. |
| `POST /api/auth/logout` | Signed in. |
| `GET /api/auth/me` | Signed in. |
| `PUT /api/auth/me` | Signed in. |
| `PUT /api/auth/password` | Signed in. |
| `GET /api/auth/sessions` | Signed in. |
| `DELETE /api/auth/sessions/{id}` | Signed in; ends one session. |
| `DELETE /api/auth/sessions` | Signed in; ends other sessions. |
| `GET /api/users` | `users:list`. |
| `POST /api/users` | `users:create`. |
| `GET /api/users/{id}` | `users:view`. |
| `PUT /api/users/{id}` | `users:update`. |
| `DELETE /api/users/{id}` | `users:delete`. |
| `GET /api/roles` | `roles:view`. |
| `POST /api/roles` | `roles:create`. |
| `GET /api/roles/{id}` | `roles:view`. |
| `PUT /api/roles/{id}` | `roles:update`. |
| `DELETE /api/roles/{id}` | `roles:delete`. |
| `PUT /api/roles/{id}/permissions` | `roles:update`; replaces all permissions. |
| `GET /api/permissions` | `roles:view`. |

Invitation and password reset emails use the active recipient's [account language](settings.md), with English as the
default. The server looks up the language in the queued email job. If the lookup fails or times out, the email uses
English. Requests for unknown or deleted accounts still return the same success response without sending an email.

The password reset page is served at the root and is public:

| Method and route | Access |
|---|---|
| `GET`, `HEAD /reset-password` | Public; reset form. |
| `GET`, `HEAD /reset-password/page.css` | Public; page stylesheet. |
| `GET`, `HEAD /reset-password/page.js` | Public; page script. |

The reset page opens in English and offers an English/Indonesia switch. It removes the token from the address bar before adding its stylesheet and sends it only to the same-origin
reset API. Authkit checks for 8–64 characters, a 72-byte UTF-8 maximum, an ASCII lowercase letter, an uppercase letter,
a digit, and a symbol. It rejects case-folded matches for the name or name parts with at least 3 characters, email local
parts before `@` with at least 3 characters, three ascending or descending ASCII letters or digits, and three identical
consecutive digits. The new password must also differ from the current one.
