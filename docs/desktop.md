# Desktop app

`desktop/src` contains the React shell. `desktop/src-tauri` owns the API client and is a separate Cargo workspace.
React calls Tauri commands. Rust holds the access token in memory and keeps the refresh token in the operating
system's credential store, scoped to the API origin. A lock in the app's local data directory allows one running
instance per origin. Desktop development and checks target macOS on Apple Silicon.

Sign-out clears local credentials before attempting server revocation, which has a five-second deadline.
Signing in requires saving the refresh token to the credential store.

From `desktop`, run `npm ci` and `npm run tauri dev` with the API running locally on port 8090. Run
`make desktop-check` from the repository root. Rust tests use a loopback HTTP server and an in-memory credential store.

Set `KEELWATCH_API_URL` when building to select the API origin. The default is `http://localhost:8090`.
Use HTTPS outside localhost. HTTPS uses the system's HTTP and HTTPS proxy settings and trusted certificates.
Localhost HTTP connects directly. On macOS, PAC scripts and the system proxy bypass list are unsupported.

From `desktop`, run `npm run tauri build` to create an ad-hoc signed macOS bundle. macOS may require approval in
Privacy & Security on first launch and may ask for Keychain access again after an update.
