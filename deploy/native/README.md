# Native deployment

Install one Lorebay server on x86_64 Debian 12 or Ubuntu 26.04 with systemd as
PID 1. nginx serves HTTPS and caller limits; `lorebayd` and `lorebay-web`
listen on loopback. Dedicated trusted-user hosts only: any local process can
reach `lorebayd` on loopback without nginx's per-caller limits.

## Usage

As root, use Python 3.11+, install Node.js 26 on `PATH` for all users (from
nodejs.org with `libatomic1` or a package source with version 26; distribution
packages are older), and supply `/srv/inputs/password.txt` with mode `0600`.

```bash
apt-get update
apt-get install -y python3 curl openssl ca-certificates tar gzip coreutils
VERSION=v0.1.4
RELEASE="https://github.com/lorebayai/lorebay/releases/download/$VERSION"
curl -fLO "$RELEASE/lorebay-deploy.tar.gz"
curl -fLO "$RELEASE/SHA256SUMS"
grep '  lorebay-deploy.tar.gz$' SHA256SUMS | sha256sum -c -
gh attestation verify lorebay-deploy.tar.gz --repo lorebayai/lorebay
tar -xzf lorebay-deploy.tar.gz
ARCHIVE=lorebayd-x86_64-unknown-linux-musl.tar.gz
curl -fL --proto '=https' --proto-redir '=https' -O "$RELEASE/$ARCHIVE"
grep -E "^[a-fA-F0-9]{64} [ *]$ARCHIVE$" SHA256SUMS | sha256sum -c -
mkdir release && tar -xzf "$ARCHIVE" -C release lorebayd
./release/lorebayd hash-password < /srv/inputs/password.txt
```

Create `/srv/inputs/users.yaml` with that hash using the
[users-file format](../README.md#usage); hashing needs no users file or server.
Remove the password input. Obtain the domain's certificate and unencrypted key:

```bash
python3 -B deploy/native/install.py install --version "$VERSION" \
  --domain lorebay.example.com --org-slug team --org-name Team --users /srv/inputs/users.yaml \
  --certificate /srv/inputs/certificate.pem --key /srv/inputs/key.pem \
  --data /srv/lorebay-data --admin alice
systemctl status lorebay lorebay-web nginx
journalctl -u lorebay -u lorebay-web
curl https://lorebay.example.com/readyz
```

HTTPS downloads are checked against `SHA256SUMS`; the optional attestation check
needs GitHub CLI. `--archives "$PWD"` reuses both root-owned regular archives and
sums without group/other write access (same for ancestors). `--release-url`
selects an HTTPS mirror. Identical repeats do nothing; changed inputs or
versions are refused. nginx installs if absent without upgrades. Restart
`lorebay-web` after patching Node.js.

Use an empty root-owned data directory or a missing path on a writable local
filesystem outside `/tmp` and `/var/tmp`. Every existing ancestor must be
root-owned, traversable by the service user, and not group- or other-writable.
Missing ancestors become root-owned `0755`; data becomes `lorebay`-owned `0700`,
with database `0600`. Existing databases are refused; stop other writers first.
The users file and all its ancestors must be root-owned and not writable by
group or others; it passes through systemd `LoadCredential=`. Supplied files
keep contents, owner and mode. Only nginx's root master reads the copied key under
`/etc/nginx/lorebay-tls` (directory `0700`, key `0600`). nginx must include
`/etc/nginx/conf.d/*.conf`; address-specific 443 listeners need manual setup.
Other sites keep their files. Without an explicit 443 `default_server`, the
installer adds a rejecting default; unknown names stop reaching the implicit
site. Installation checks that nginx serves the supplied certificate.

Replace the certificate, or uninstall while keeping data and supplied inputs:

```bash
python3 -B /opt/lorebay/deploy/common/replace-certificate.py \
  --domain lorebay.example.com --certificate /srv/inputs/new.pem \
  --key /srv/inputs/new-key.pem
python3 -B deploy/native/install.py uninstall
```

Replacement validates the staged pair and nginx configuration, reloads, checks
the served certificate, then deletes the previous pair. Failure restores it.
For a container, use `--directory` for the host-mounted certificate directory,
`--container` for nginx and `--connect` for its reachable address on port 443.
`--nginx-directory` defaults to `/etc/nginx/lorebay-tls`; mount the whole directory.
Uninstall retains nginx, transfers kept data and its contents to root, removes
the service account, and reloads running nginx. Reinstall with a new empty path.

For loopback access, set `bases.web` in `/etc/lorebay/lorebayd.json` and the
three `WEB__BASES__*` addresses in `/etc/lorebay/web.env` to `http://127.0.0.1:8080`
(keeping `/api` and `/mcp`), restart `lorebay` and `lorebay-web`, and forward
8080 over SSH. Origin changes invalidate tokens; restore HTTPS and restart both.

## Configuration

Paths use letters, digits, `/`, `.`, `_`, `-` and must be absolute. Required:
`--domain` (lowercase DNS), `--users`, `--certificate`, `--key`, `--data`, `--admin`
(Server admin's username); `--org-slug`/`--org-name` default to `team`/`Team`.
Loopback ports 8080 to 8083 must be free; select `--version` explicitly.
Addresses live in `/etc/lorebay/lorebayd.json` (`root:lorebay`, 0640) and
`/etc/lorebay/web.env` (`root:root`, 0600); back up both generated keys.
nginx forwards IPs (trust 127.0.0.1) with default bases and two app budgets of
1000. Custom API prefixes update the content upload location and registration and
device maps in [nginx.conf.in](../common/nginx.conf.in). Keep its 9 MiB body
limit for 8 MiB parts; run `nginx -t` before reload.
[All keys](../../services/daemon/README.md#configuration).
