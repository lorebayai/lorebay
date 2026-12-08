# Native deployment

Install one Lorebay server on x86_64 Debian 12 or Ubuntu 26.04 with systemd as
PID 1. nginx serves HTTPS and caller limits; `lorebayd` listens on loopback.
A native install requires a dedicated host whose local users are trusted: any
local process can reach `lorebayd` on loopback without nginx's per-caller limits.

## Usage

As root, use Python 3.11+ and supply `/srv/inputs/password.txt` with mode `0600`.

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
  --data /srv/lorebay-data
systemctl status lorebay nginx
journalctl -u lorebay
curl https://lorebay.example.com/readyz
```

HTTPS downloads are checked against `SHA256SUMS`; the optional attestation check
needs GitHub CLI. `--archives "$PWD"` reuses
root-owned regular archives/sums files without group/other write access; the
directory and ancestors must also be root-owned without group/other write.
`--release-url` selects an HTTPS mirror. Identical repeats do nothing; changed
inputs or versions are refused. nginx installs if absent without upgrades.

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

For single-host use, set `bases.web` in `/etc/lorebay/lorebayd.json` to the
loopback origin, e.g. `http://127.0.0.1:8080`, and `systemctl restart lorebay`; SSH
forwarding needs the same local port (`ssh -L 8080:127.0.0.1:8080 server`). Domain
sign-ins are refused while set; changing origin invalidates access tokens (`lorebay logout` ends one). Restore HTTPS and restart.

Run `moon run deploy:check` from the repo root with Docker, OpenSSL and Python 3.11+.

## Configuration

Paths use letters, digits, `/`, `.`, `_`, `-` and must be absolute. Required:
`--domain` (lowercase DNS), `--users`, `--certificate`, `--key`, `--data`;
`--org-slug`/`--org-name` default to `team`/`Team`.
Loopback ports 8080, 8081 and 8082 must be free; select `--version` explicitly.
The installer generates `identity.hash_key` once in `/etc/lorebay/lorebayd.json`
(`root:lorebay`, 0640); back it up. nginx forwards IPs; trust is 127.0.0.1.
nginx uses default bases and application budgets of 1000. Custom API prefixes
must update login, registration, device and verification maps in
[nginx.conf.in](../common/nginx.conf.in); web prefixes also move `/files/`.
Match `client_max_body_size` to `upload_size_limit_bytes`; run `nginx -t`
before reload. [All keys](../../services/daemon/README.md#configuration).
