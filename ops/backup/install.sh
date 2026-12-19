#!/bin/sh
# Run as root on the dedicated Debian 13 backup host.
set -eu
cd "$(dirname "$0")"
test "$(id -u)" = 0 || { echo "Run as root" >&2; exit 1; }
test "$(dpkg --print-architecture)" = amd64 || { echo "Expected amd64" >&2; exit 1; }
sha256sum -c SHA256SUMS
if ! id vnas-backup >/dev/null 2>&1; then
    useradd --system --user-group --home-dir /var/lib/vnas --no-create-home \
        --shell /usr/sbin/nologin vnas-backup
fi
install -d -m 0700 /etc/vnas
if [ ! -e /etc/vnas/backup.env ]; then
    install -m 0600 /dev/null /etc/vnas/backup.env
fi
install -m 0755 datafeed_fetcher /usr/local/bin/datafeed_fetcher.new
mv -f /usr/local/bin/datafeed_fetcher.new /usr/local/bin/datafeed_fetcher
install -m 0644 vnas-backup.service /etc/systemd/system/vnas-backup.service
systemctl daemon-reload
if systemctl is-active --quiet vnas-backup.service; then
    systemctl restart vnas-backup.service
    for attempt in $(seq 1 45); do
        if wget -qO- --timeout=2 --tries=1 http://127.0.0.1:3000/health; then
            echo
            exit 0
        fi
        sleep 2
    done
    echo "Backup not ready. Check journalctl -u vnas-backup and preserve /var/lib/vnas." >&2
    exit 1
fi
echo "Configure /etc/vnas/backup.env before running systemctl enable --now vnas-backup"
