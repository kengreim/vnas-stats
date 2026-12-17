# vNAS Stats frontend

The Solid 2 app uses Vite, Solid Router and TanStack Query. Run these commands from `frontend/` with Node 26 and pnpm 12.29.0.

```sh
pnpm install --frozen-lockfile
pnpm dev
```

Open `http://localhost:5173`. The default development API is `http://localhost:8080`. For a quick check of public rankings without a local API, `pnpm dev-live-api` uses the production API and disables sign-in.

## Sign-in configuration

Serve the site and Rust API on the same site with separate origins. Use HTTPS subdomains in production. For local HTTP, use the same loopback hostname on both ports. Mixing `localhost` and `127.0.0.1` breaks the cookie flow.

| Setting | Local example | Production example |
| --- | --- | --- |
| Frontend build variable `VITE_API_BASE_URL` | `http://localhost:8080` | `https://api.vnas-stats.com` |
| API `VNAS_STATS__OAUTH__REDIRECT_URL` | `http://localhost:8080/v1/auth/callback` | `https://api.vnas-stats.com/v1/auth/callback` |
| API `VNAS_STATS__OAUTH__FRONTEND_LOGIN_SUCCESS_URL` | `http://localhost:5173/` | `https://vnas-stats.com/` |
| API `VNAS_STATS__OAUTH__ENVIRONMENT` | `Development` | `Live` |

Register the exact API callback with VATSIM Connect. Set `VNAS_STATS__OAUTH__CLIENT_ID` and `VNAS_STATS__OAUTH__CLIENT_SECRET` on the API only. The API uses the [PostgreSQL sessions table](../backend/shared/migrations/20251217062806_create_sessions_table.sql). Keep all secrets out of Vite variables and the frontend bundle.

The success URL supplies the single trusted browser origin and the default return page. The API stores OAuth state, the PKCE verifier and the requested return path in a server-side session. A successful callback rotates the session ID, stores the CID and returns to the requested frontend page. Cancelling returns to the page without signing in. The host-only cookie uses HttpOnly, SameSite=Lax and a seven-day expiry. HTTPS callbacks also enable Secure.

- The [auth provider](src/auth/AuthProvider.tsx) checks `GET /v1/auth/me` at startup and on focus. A 401 means signed out. Public rankings work independently.
- Use `RequireAuth` for private views and `useAuth().privateRequest` for requests that need the session cookie. Key personal queries with `["private", cid, ...]` and pass the query's abort signal to the request. Logout, an expired session and account changes clear private queries.
- Sign out with `POST /v1/auth/logout` from the configured browser origin. Successful logout clears the cookie and returns 204.
- Leave `VNAS_UNWRAPPED_SHARE_ORIGIN` unset on the API to disable public links. To enable links, follow the [sharing rollout steps](../docs/2026-unwrapped.md) and set it to the exact frontend origin.

## Unwrapped

Open `/unwrapped` for the latest publication or `/unwrapped/2026` for a specific year. Switch to an ARTCC such as `/unwrapped/2026/artccs/ZOA` or sign in for `/unwrapped/2026/me`. With a [local preview API](../docs/2026-unwrapped.md) running, use `VITE_UNWRAPPED_PREVIEW_YEAR=2026 pnpm dev` to inspect an unpublished edition. Only development builds read the preview setting.

On desktop, scroll through the story or pick a section from the navigation bar. The share image follows the active section. On narrower screens, use Back, Next or horizontal swipes. Arrow keys work in both layouts. Each section has a PNG and text version. Open **See all comparisons** to choose a group and preview a comparison image. Personal links are a separate opt-in action for published editions. **Share my Unwrapped** shows the same API-filtered fields as the recipient page. Save the URL when it appears. The owner can change its fields or revoke it later, but a lost URL requires replacement.

## Verification

```sh
pnpm typecheck
pnpm peers check
pnpm exec playwright install chromium --only-shell
pnpm test
pnpm build
```

The browser tests require Chromium system libraries and the Rust toolchain. Playwright starts Vite on port 4173 and a test build of the Rust API on port 4174, both on loopback. The suite uses a local VATSIM stand-in, in-memory sessions and synthetic rankings. The default run requires no live credentials or database and skips the share-link lifecycle test.

Run `pnpm test:postgres` with Docker access to include the lifecycle test and exercise the Rust report routes. The script starts PostgreSQL 18 on a random loopback port, applies the Unwrapped migrations, publishes a synthetic edition in that container and stops the container on exit. It never needs a production dump.

Before rollout, check the registered VATSIM callback and the exact deployed origin in a browser. Start on a historical Iron Mic page, sign in, confirm the CID and return URL, reload and sign out. Verify that a second tab also signs out.

## Deployment

`pnpm build` emits `dist/`. The existing [Cloudflare configuration](wrangler.toml) serves it with an SPA fallback. The production build defaults to `https://api.vnas-stats.com`. Set `VITE_API_BASE_URL` at build time to override it.

The optional Docker image builds with Node 26 and serves the same static files with nginx on port 8000. This example targets a local API. Set the frontend success URL to `http://localhost:8000/` for that test.

```sh
docker build --build-arg VITE_API_BASE_URL=http://localhost:8080 -t vnas-stats-frontend .
docker run --rm -p 127.0.0.1:8000:8000 vnas-stats-frontend
```
