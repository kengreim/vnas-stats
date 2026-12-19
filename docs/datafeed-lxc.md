# Run the R2 backup in a Debian 13 LXC

This is an alternative to the backup Compose deployment in [step 2 of the maintenance guide](datafeed-coolify.md#2-start-and-prove-coverage-on-the-backup-vm). Use **one** backup uploader for the bucket prefix. Leave the production fetcher running while you set this up.

Use a dedicated unprivileged Debian 13 amd64 container with systemd, start at boot, outbound HTTPS and working DNS. Check that the Proxmox host clock is synchronized. The service listens only on loopback. The LXC needs no Docker, nesting, compiler or production database access.

## Build and transfer

On the build host, check out the same revision as the production fetcher. Run from the repository root with access to Docker. Replace the SSH destination with your account on the LXC.

```bash
ops/backup/build.sh "$HOME/vnas-backup.tar.gz"
scp "$HOME/vnas-backup.tar.gz" user@backup-host:
```

Compare the printed checksum with `sha256sum ~/vnas-backup.tar.gz` on the LXC. The bundle contains the release executable from the Debian 13 fetcher image, the systemd unit, an installer and checksums. It contains no credentials.

## Install on the LXC

Use a sudo-capable account, or omit `sudo` when logged in as root.

```bash
sudo apt-get update
sudo apt-get install -y ca-certificates libssl3t64 libgcc-s1 wget
stage=$(mktemp -d)
tar -xzf "$HOME/vnas-backup.tar.gz" -C "$stage"
sudo "$stage/install.sh"
sudo nano /etc/vnas/backup.env
```

Enter only the [four backup variables](production-environment.md#backup-fetcher-on-the-separate-vm) using the private bucket's **Object Read & Write** credentials. The installer creates a root-only file. The unit supplies the role, spool path, 15-second interval and logging settings.

```bash
sudo systemctl enable --now vnas-backup
sudo systemctl status vnas-backup --no-pager
sudo journalctl -u vnas-backup -n 20 --no-pager
wget -qO- http://127.0.0.1:3000/health
df -h /var/lib/vnas
```

Wait at least a minute and repeat the health check. Verify that both timestamps advance, `retrying=false` and new objects appear in R2 under `vnas-polls/v1/` about 15 seconds apart. Only then proceed to [stage production settings](datafeed-coolify.md#3-stage-the-production-settings-before-downtime). Use these LXC health checks in place of the backup Compose commands throughout maintenance.

## Update

While the primary is healthy, rebuild, transfer and verify the new archive, then extract into a fresh temporary directory and rerun `install.sh` as root. The installer preserves the configuration and restarts an active service, checking readiness for about 90 seconds. A stopped service stays stopped. Repeat the one-minute checks before relying on the backup. Keep the previous archive for rollback and preserve `/var/lib/vnas/backup`, which holds polls pending upload.
