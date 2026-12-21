#!/bin/sh
# Build on the Docker host. The target only needs the files in the archive.
set -eu
dest=${1:?Usage: build.sh /path/to/vnas-backup.tar.gz}
here=$(cd "$(dirname "$0")" && pwd)
backend="$here/../../backend"
stage=$(mktemp -d)
container=
cleanup() {
    if [ -n "$container" ]; then docker rm "$container" >/dev/null; fi
    rm -rf -- "$stage"
}
trap cleanup EXIT
docker build --platform linux/amd64 --iidfile "$stage/image" \
    -f "$backend/Fetcher.Dockerfile" "$backend"
container=$(docker create --platform linux/amd64 "$(cat "$stage/image")")
docker cp "$container:/usr/local/bin/datafeed_fetcher" "$stage/datafeed_fetcher"
cp "$here/vnas-backup.service" "$here/install.sh" "$stage/"
(cd "$stage" && sha256sum datafeed_fetcher vnas-backup.service install.sh >SHA256SUMS)
tar -C "$stage" -czf "$dest" datafeed_fetcher vnas-backup.service install.sh SHA256SUMS
sha256sum "$dest"
