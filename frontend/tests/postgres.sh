#!/usr/bin/env bash
# Run the real Rust handlers against a disposable, loopback-only PostgreSQL instance.
set -euo pipefail
VNAS_PLAYWRIGHT_PG_PASSWORD="$(node -p 'crypto.randomUUID()')"
export VNAS_PLAYWRIGHT_PG_PASSWORD
export VNAS_UNWRAPPED_SHARE_ORIGIN=http://127.0.0.1:4173
container=$(POSTGRES_PASSWORD="$VNAS_PLAYWRIGHT_PG_PASSWORD" docker run -d --rm \
  -e POSTGRES_PASSWORD -e POSTGRES_DB=vnas_playwright -p 127.0.0.1::5432 postgres:18)
trap 'docker stop --timeout 2 "$container" >/dev/null' EXIT
VNAS_PLAYWRIGHT_PG_PORT=$(docker port "$container" 5432/tcp | cut -d: -f2)
export VNAS_PLAYWRIGHT_PG_PORT
for attempt in {1..60}; do
  if docker exec "$container" pg_isready -h 127.0.0.1 -U postgres >/dev/null; then break; fi
  sleep 1
done
fixture=$(node --input-type=module -e 'import {payload} from "./tests/edition.ts"; console.log(JSON.stringify(payload))')
cat ../backend/shared/migrations/20250325162010_initial_create.sql \
    ../backend/shared/migrations/20261219000000_datafeed_recovery.sql \
    ../backend/shared/migrations/20261219010000_datafeed_recovery_audit.sql \
    ../backend/shared/migrations/20261222000000_datafeed_daily_stats.sql tests/collection.sql \
    ../backend/shared/migrations/20261216000000_create_unwrapped.sql \
    ../backend/shared/migrations/20261216010000_create_unwrapped_share_links.sql \
    ../backend/shared/migrations/20261218000000_publish_unwrapped_ytd.sql tests/edition.sql |
  docker exec -i "$container" psql -Xq -U postgres -d vnas_playwright -v ON_ERROR_STOP=1 -v fixture="$fixture"
# Keep the minimal 2026 fixture to cover older editions. Generate the latest
# edition with the real Rust calculations, serializer and publication tables.
(cd ../backend && cargo test --locked --release -p unwrapped_processor \
  database_test::publish_browser_edition -- --ignored --exact)
pnpm exec playwright test --reporter=list "$@"
