#!/usr/bin/env bash
# Disposable database only. Never use an existing DATABASE_URL.
set -euo pipefail
cd "$(dirname "$0")"
export POSTGRES_PASSWORD
POSTGRES_PASSWORD=$(openssl rand -hex 24)
db=$(docker run -d --rm -p 127.0.0.1::5432 -e POSTGRES_PASSWORD postgres:18)
trap 'docker stop "$db" >/dev/null' EXIT
for attempt in {1..60}; do
    if docker exec "$db" pg_isready -qh 127.0.0.1 -U postgres; then break; fi
    sleep 1
done
port=$(docker port "$db" 5432/tcp)
export DATABASE_URL="postgres://postgres:$POSTGRES_PASSWORD@$port/postgres"
cargo test --locked -p datafeed_fetcher -p datafeed_processor -- --include-ignored
