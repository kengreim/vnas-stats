#!/usr/bin/env bash
# Run only on the independent capture host.
set -euo pipefail
umask 077
cd "$(dirname "$0")"
[[ ${RUN:-} =~ ^[a-z0-9][a-z0-9-]{0,39}$ ]] || { echo 'Set RUN to a new lowercase run name' >&2; exit 1; }
dir=$HOME/.local/state/vnas-recovery/$RUN
mkdir -p "$dir"
exec 9>"$dir/lock"
flock -n 9
if [[ ! -s "$dir/password" ]]; then
    [[ ${1:-} == prepare ]] || { echo 'Run prepare first' >&2; exit 1; }
    openssl rand -hex 32 > "$dir/password"
fi
CAPTURE_PASSWORD=$(cat "$dir/password")
export CAPTURE_PASSWORD
compose() { docker compose -p "vnas-recovery-$RUN" -f compose.yaml "$@"; }
query() { compose exec -T db psql -XqAtw -v ON_ERROR_STOP=1 -U postgres -c "$1"; }
healthy() {
    local health
    health=$(compose exec -T fetcher wget -qO- http://127.0.0.1:3000/health)
    [[ $health == *'In-memory queue length: 0' ]] || { echo 'Check fetcher retry queue' >&2; exit 1; }
    echo "$health"
}
case ${1:-} in
    prepare)
        compose build fetcher
        compose up -d --wait db
        query 'SELECT count(*) AS captured FROM public.datafeed_queue'
        ;;
    start)
        compose up -d --no-build fetcher
        ;;
    status)
        compose ps -a
        query "SELECT json_build_object('polls',count(*),'first',min(created_at),
            'last',max(created_at),'age_seconds',round(extract(epoch FROM now()-max(created_at))),
            'max_gap_seconds',round(extract(epoch FROM max(gap))),
            'size',pg_size_pretty(pg_total_relation_size('public.datafeed_queue')))
            FROM (SELECT created_at,created_at-lag(created_at) OVER (ORDER BY created_at) gap
                  FROM public.datafeed_queue) q"
        healthy
        [[ $(query "SELECT count(*)>=3 AND max(created_at)>now()-interval '45 seconds' FROM public.datafeed_queue") == t ]] ||
            { echo 'Waiting for at least three polls and a fresh enqueue' >&2; exit 1; }
        ;;
    export)
        id=$(compose ps -aq fetcher)
        if [[ $(docker inspect -f '{{.State.Running}}' "$id") == true ]]; then
            healthy
            compose stop fetcher
        fi
        [[ $(docker inspect -f '{{.State.Status}}:{{.State.ExitCode}}' "$id") == exited:0 ]] ||
            { echo 'Fetcher did not stop cleanly. Inspect before exporting.' >&2; exit 1; }

        # Publish only a complete snapshot.
        query 'COPY (SELECT id,updated_at,payload,created_at FROM public.datafeed_queue ORDER BY created_at,id) TO STDOUT' |
            gzip -1 > "$dir/queue.copy.gz.part"
        cd "$dir"
        gzip -t queue.copy.gz.part
        mv queue.copy.gz.part queue.copy.gz
        sha256sum queue.copy.gz
        echo "$dir/queue.copy.gz"
        ;;
    down)
        compose down
        ;;
    *) echo 'Usage: capture.sh prepare|start|status|export|down' >&2; exit 1 ;;
esac
