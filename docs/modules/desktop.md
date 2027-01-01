# Desktop app

`desktop/src` contains the React shell. `desktop/src-tauri` owns the API client and is a separate Cargo workspace.
React calls Tauri commands. Rust holds the access token in memory and keeps the refresh token in the operating
system's credential store, scoped to the API origin. A lock in the app's local data directory allows one running
instance per origin. Desktop development and checks target macOS on Apple Silicon.

The React app includes sign-in, an overview, server and service details, and Settings. Monitoring data refreshes every
30 seconds while the window is visible. A failed refresh keeps the last data visible and shows when it was last updated,
with a date if it was a different local day. An initial load failure offers a retry. Losing network access does not clear
the session. User lists and server lists load all pages; incidents and check results load more pages on request, and check
results load only after they are opened.

The header color shows the situation: red for an outage, green when everything that is checked is up, and blue when that
is not certain or does not apply. The overview title names the service that is down, or counts them. Each service is one
card with its last 24 hours as one bar per hour; a click anywhere on the card opens the service. A service page adds the
average response time per 15 minutes. With an older server that lacks these fields or routes, the bars, causes and chart
are left out.

An active service last reported up shows as uncertain if its last check was more than five minutes old when PostgreSQL
read it, its latest latency is missing, or the timestamps cannot establish freshness. The desktop compares the two
timestamps from the API. Lists put uncertain services after outages.

Settings has the tab My account, and the tab Users for people with `users:list` or `users:create`; superadmins see it by
role. Invitations can be resent from Users. Role changes and user deletion are not available in this stage. My account
holds the language, the password, the signed-in devices and sign-out. If the saved session cannot be read, the app offers
a retry and a way to sign in.

Texts live in `desktop/src/lib/i18n/en.ts` and `id.ts`. Both have the same type, so a missing translation fails the build.
English is the default. The account's language wins after sign-in and is remembered on the device for the sign-in page. A
language picked on the sign-in page is saved to the account at the next sign-in, also after a restart. Names and notes
are never translated.

Sign-out clears local credentials before attempting server revocation, which has a five-second deadline.
Signing in requires saving the refresh token to the credential store.

From `desktop`, run `npm ci` and `npm run tauri dev` with the API running locally on port 8090. `npm run dev` starts
the Vite UI by itself. `npm test` runs the React tests, and `npm run build` type-checks and builds the UI. Run
`make desktop-check` from the repository root for the desktop Rust checks and React tests. Rust tests use a loopback
HTTP server and an in-memory credential store.

Set `KEELWATCH_API_URL` when building to select the API origin. The default is `http://localhost:8090`.
Use HTTPS outside localhost. HTTPS uses the system's HTTP and HTTPS proxy settings and trusted certificates.
Localhost HTTP connects directly. On macOS, PAC scripts and the system proxy bypass list are unsupported.

From `desktop`, run `npm run tauri build` to create an ad-hoc signed macOS bundle. macOS may require approval in
Privacy & Security on first launch and may ask for Keychain access again after an update.
