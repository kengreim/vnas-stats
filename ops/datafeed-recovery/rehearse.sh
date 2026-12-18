#!/usr/bin/env bash
# Synthetic feeds only. Never start the real capture fetcher in this test.
set -euo pipefail
umask 077
cd "$(dirname "$0")"
processor_bin=$(realpath ../../backend/target/release/datafeed_processor)
test -x "$processor_bin" || { echo 'Build datafeed_processor --release first' >&2; exit 1; }
export RUN="test-$(openssl rand -hex 6)"
scratch=$(mktemp -d)
export HOME="$scratch"
dir=$HOME/.local/state/vnas-recovery/$RUN
mkdir -p "$dir"
export CAPTURE_PASSWORD
CAPTURE_PASSWORD=$(openssl rand -hex 20)
echo "$CAPTURE_PASSWORD" > "$dir/password"
cat > "$HOME/datafeed_fetcher" <<'SH'
#!/bin/sh
trap 'exit 0' TERM
while :; do sleep 1; done
SH
cat > "$HOME/wget" <<'SH'
#!/bin/sh
echo 'Datafeed last successfully fetched: fixture. In-memory queue length: 0'
SH
chmod 700 "$HOME/datafeed_fetcher" "$HOME/wget"
cat > "$HOME/mock.yaml" <<EOF2
services:
  fetcher:
    image: postgres:18
    entrypoint: /datafeed_fetcher
    stop_signal: SIGTERM
    volumes:
      - $HOME/datafeed_fetcher:/datafeed_fetcher:ro
      - $HOME/wget:/usr/local/bin/wget:ro
EOF2
project="vnas-recovery-$RUN"
compose() { docker compose -p "$project" -f compose.yaml -f "$HOME/mock.yaml" "$@"; }
cleanup() {
    for id in "${processor:-}" "${fetcher:-}" "${db:-}"; do
        if [[ -n "$id" ]]; then docker rm -fv "$id" >/dev/null; fi
    done
    compose down -v
    rm -rf -- "$scratch"
}
trap cleanup EXIT
compose up -d --no-build --wait
export POSTGRES_PASSWORD
POSTGRES_PASSWORD=$(openssl rand -hex 20)
db=$(docker run -d --network none -e POSTGRES_PASSWORD postgres:18)
query() { docker exec -i "$db" psql -XAtq -v ON_ERROR_STOP=1 -U postgres "$@"; }
for n in {1..60}; do
    if docker exec "$db" pg_isready -h 127.0.0.1 -U postgres -q; then break; fi
    sleep 1
done
export VNAS_STATS__POSTGRES__CONNECTION_STRING="postgresql://postgres:$POSTGRES_PASSWORD@127.0.0.1:5432/postgres"
processor=$(docker run -d --network container:"$db" --stop-signal SIGTERM --restart on-failure:3 \
    -v "$processor_bin:/datafeed_processor:ro" -e RUST_LOG=warn -e VNAS_STATS__POSTGRES__CONNECTION_STRING \
    --entrypoint /datafeed_processor postgres:18)
fetcher=$(docker run -d --network none --stop-signal SIGTERM --restart always -v "$HOME/datafeed_fetcher:/datafeed_fetcher:ro" \
    -v "$HOME/wget:/usr/local/bin/wget:ro" --entrypoint /datafeed_fetcher postgres:18)
for n in {1..30}; do
    if [[ $(query -c "select to_regclass('datafeed_messages') is not null") == t ]]; then break; fi
    sleep 1
done
query <<'SQL'
INSERT INTO facilities(id,facility_type,root_artcc_id,name,last_updated_at)
VALUES ('ZOA','Artcc','ZOA','Synthetic',now());
INSERT INTO facility_positions(id,facility_id,name,starred,last_updated_at)
VALUES ('OAK','ZOA','Synthetic',false,now());
SQL
base=$(query -c "select to_json(now()-interval '90 seconds')#>>'{}'")
feeds() {
    cat <<SQL
INSERT INTO datafeed_queue (id,created_at,updated_at,payload)
SELECT uuidv7(), '$base'::timestamptz + n*interval '15 seconds', ts,
       jsonb_build_object('updatedAt',ts,'controllers',
           CASE WHEN version IN (2,4) THEN
           '[{"artccId":"ZOA","primaryFacilityId":"ZOA","primaryPositionId":"OAK",
              "role":"Controller","positions":[],"isActive":true,"isObserver":false,
              "loginTime":"$base","vatsimData":{"cid":"1234567","realName":"Fixture",
              "controllerInfo":"","userRating":"Controller1","requestedRating":"Controller1",
              "callsign":"OAK_CTR","facilityType":"Center","primaryFrequency":123450}}]'::jsonb
           ELSE '[]'::jsonb END,'extra',E'fixture\\t\\n')
FROM (SELECT n,version,'$base'::timestamptz + version*interval '15 seconds' ts
      FROM (VALUES $1) v(n,version)) f;
NOTIFY datafeed_queue;
SQL
}
feeds '(0,0)' | query
for n in {1..10}; do
    if [[ $(query -c 'select count(*) from datafeed_messages') == 1 ]]; then break; fi
    query -c 'NOTIFY datafeed_queue'
    sleep 1
done
feeds '(-1,0),(1,0),(2,2),(3,2),(4,4),(5,4),(6,5)' |
    compose exec -T db psql -Xq -v ON_ERROR_STOP=1 -U postgres
./capture.sh status
./production.py init --db "$db" --fetcher "$fetcher" --processor "$processor" --user postgres --database postgres
./production.py hold
./production.py check
expect_failure() {
    if "$@"; then echo "Expected rejection: $*" >&2; exit 1; fi
}
expect_failure ./production.py start-processor
docker restart "$db"
for n in {1..30}; do
    if docker exec "$db" pg_isready -h 127.0.0.1 -U postgres -q; then break; fi
    sleep 1
done
./production.py check
./production.py resume-fetcher &
job=$!
while [[ $(docker inspect -f '{{.State.Running}}' "$fetcher") != true ]]; do
    kill -0 "$job"
    sleep 1
done
feeds '(5,4),(6,6)' | query
wait "$job"
./capture.sh export
file=$dir/queue.copy.gz
digest=$(sha256sum "$file" | cut -d' ' -f1)
expect_failure ./production.py review "$file" --sha256 "$(openssl rand -hex 32)"
gzip -dc "$file" | sed '2,4d' | gzip > "$dir/gap.gz"
expect_failure ./production.py review "$dir/gap.gz" --sha256 "$(sha256sum "$dir/gap.gz" | cut -d' ' -f1)"
gzip -dc "$file" | sed '1d' | gzip > "$dir/late.gz"
expect_failure ./production.py review "$dir/late.gz" --sha256 "$(sha256sum "$dir/late.gz" | cut -d' ' -f1)"
./production.py review "$file" --sha256 "$digest"
test "$(query -c 'select count(*) from datafeed_queue')" = 2
./production.py apply "$file"
./production.py apply "$file"
test "$(query -c 'select count(*) from datafeed_queue')" = 7
./production.py start-processor
for n in {1..20}; do
    if [[ $(query -c 'select count(*) from datafeed_messages') == 8 ]]; then break; fi
    sleep 1
done
./production.py verify
./production.py status
test "$(query -c 'select count(distinct queue_id) from datafeed_messages')" = 8
test "$(query -c 'select count(*) from datafeed_payloads')" = 5
test "$(query -c 'select count(*) from session_activity_stats')" = 5
test "$(query -c 'select count(*) from controller_sessions where not is_active')" = 1
test "$(docker inspect -f '{{.HostConfig.RestartPolicy.MaximumRetryCount}}' "$processor")" = 3
test "$(docker inspect -f '{{.HostConfig.RestartPolicy.Name}}' "$fetcher")" = always
# The original IDs and history can no longer be used to run a second replay.
expect_failure ./production.py apply "$file"
RUN="$RUN-interrupted"
./production.py init --db "$db" --fetcher "$fetcher" --processor "$processor" --user postgres --database postgres
./production.py hold
query -c 'INSERT INTO datafeed_messages(id,queue_id,payload_id,enqueued_at)
          SELECT uuidv7(),uuidv7(),id,now() FROM datafeed_payloads LIMIT 1'
expect_failure ./production.py check
docker start "$processor"
expect_failure ./production.py resume-fetcher
docker stop "$processor"
expect_failure ./production.py check
echo "Rehearsal passed"
