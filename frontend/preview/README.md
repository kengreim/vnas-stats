# Unwrapped feedback preview

This is a standalone Solid application for Cloudflare Pages. It uses the same
report selector, story components, charts and PNG renderer as the main app.
Its own entry point, Vite root and public directory keep it out of the
production build. The main app supplies the authenticated link editor. This
preview has no sign-in or link management.

## Build a release

Run these commands from `frontend/` with the existing Node 26 and pnpm setup.
Packaging uses Python 3's standard library. Browser tests use Playwright Chromium.

```sh
pnpm preview:export
pnpm preview:build
pnpm preview:test
```

Only the export needs the local preview API running at `127.0.0.1:8080` with a
pinned report. It reads the 2026 aggregate endpoints, checks that every ARTCC
belongs to the same report, preserves suppression and writes an allowlisted
snapshot to `preview/data/reports.json`. Public records include hours, active days,
favorite callsigns and session duration rankings without names, CIDs or session dates.
The snapshot includes headcounts at each scope’s staffing peak by position and rating.
Iron Mic shows monthly winners and annual category leaders, plus second and third place for vNAS.
These details can still be recognizable to other controllers. Repeat the export when the data changes.
For UI changes, reuse the snapshot and run `pnpm preview:dev` or rebuild and test.
The snapshot, build output and ZIP are ignored by Git.

The build includes the snapshot as a separate JavaScript asset alongside the viewer. The five controller examples,
including their ranks, are generated locally from fictional shifts. The test
suite serves the built files, applies the release connection policy and checks
navigation, the examples and image export with API calls blocked.

## Share for feedback

Use a separate [Cloudflare Pages Direct Upload project](https://developers.cloudflare.com/pages/get-started/direct-upload/).
Upload `preview/vnas-unwrapped-preview.zip` in the dashboard, or use the
`preview/dist/` directory. The archive has `index.html` and `_headers` at
its root. Leave out a top-level `404.html` so [Pages can serve deep links](https://developers.cloudflare.com/pages/configuration/serving-pages/).
The main site's Wrangler configuration is unrelated to this build.

Try these paths on the preview domain.

- `/` opens the network recap.
- `/unwrapped/2026/artccs/ZOA` opens Oakland.
- `/unwrapped/2026/sample/visiting` opens the three-ARTCC example.

Anyone able to load the preview can download the full snapshot including leaderboards.
The noindex header discourages indexing. Use access controls on the deployment
if the feedback group needs to be restricted.
