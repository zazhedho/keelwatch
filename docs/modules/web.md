# Browser app

The browser interface is served by the Rust server from `WEB_DIR`. It uses the same routes as the Tauri interface and
sends same-origin requests with `fetch`. Browser sign-in uses `POST /api/auth/web/login`; the server stores the session
in an `HttpOnly` cookie. Page code never receives or stores an access token. Sign out asks the server to expire the
cookie.

The public app starts at `/`. The interface also supports `/servers/{id}`, `/services/{id}`, `/settings`, and
`/settings/users`, so these addresses can be bookmarked and reloaded. Password resets are served at `/reset-password`.

## Local development

Start Keelwatch at `http://localhost:8090`, then run the Vite server from `web/`:

```bash
npm ci --ignore-scripts
npm run dev
```

Vite serves the app at `http://localhost:1420` and proxies `/api` and `/reset-password` to the server without changing
the browser `Origin`. Set `WEB_ORIGIN=http://localhost:1420` in `.env` and restart Keelwatch before signing in.

To serve the built app directly from Keelwatch, run `npm run build` in `web/`, then set `WEB_DIR=web/dist` and
`WEB_ORIGIN=http://localhost:8090`. Restart Keelwatch after each build because it reads `index.html` at startup. The
server serves the app and its files from the same origin.

## Deployment

Set `WEB_DIR` to the directory containing the built `index.html`. Set `WEB_ORIGIN` to the exact HTTPS origin, with no
path, such as `https://keelwatch.imyourz.com`. The browser session cookie is scoped to that origin. Reverse proxies must
not cache `/api/` responses. Hashed files under `/assets/` may be cached for a year; root icons and the manifest are
served with revalidation.
