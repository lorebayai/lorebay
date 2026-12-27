# Docker deployment

Run one Lorebay server with Docker Compose on x86_64 Linux. nginx serves HTTPS;
`lorebayd` and its web process share one image, run as UID/GID 65532 and publish no port.
The aarch64 image passes the readiness smoke but is not deployment-qualified.

## Usage

Install Docker with Compose, Python 3.11+, OpenSSL, curl, coreutils and util-linux. Download
and check the deployment bundle as root; optional attestations require GitHub CLI:

```bash
mkdir -p /srv/lorebay
cd /srv/lorebay
VERSION=v0.1.4
RELEASE="https://github.com/lorebayai/lorebay/releases/download/$VERSION"
curl -fLO "$RELEASE/lorebay-deploy.tar.gz"
curl -fLO "$RELEASE/SHA256SUMS"
grep '  lorebay-deploy.tar.gz$' SHA256SUMS | sha256sum -c -
gh attestation verify lorebay-deploy.tar.gz --repo lorebayai/lorebay
gh attestation verify oci://ghcr.io/lorebayai/lorebayd:${VERSION#v} --repo lorebayai/lorebay
tar -xzf lorebay-deploy.tar.gz
docker run --rm -i ghcr.io/lorebayai/lorebayd:${VERSION#v} hash-password < /srv/inputs/password.txt
install -m 0600 deploy/docker/example.env /srv/lorebay.env
install -m 0644 deploy/docker/lorebayd.json /srv/inputs/lorebayd.json
```

Edit `/srv/lorebay.env` using the table below and add `server_admins` to `/srv/inputs/lorebayd.json`, with users formatted as
[documented](../README.md#usage) via `lorebayd hash-password` and an empty
local data path. Before first start, check ownership, readability and running writers:

```bash
set -a; . /srv/lorebay.env; set +a
test -d "$DATA_DIRECTORY"
stat -c '%u:%g %a %n' "$DATA_DIRECTORY" "$USERS_FILE" "$CONFIG_FILE"
test -r "$USERS_FILE" && test -r "$CONFIG_FILE"
pgrep -a lorebayd || true
docker ps --no-trunc --format '{{.Names}} {{.Mounts}}'
sudo chown 65532:65532 "$DATA_DIRECTORY" "$USERS_FILE"
sudo chmod 0700 "$DATA_DIRECTORY"
sudo chmod 0400 "$USERS_FILE"
sudo setpriv --reuid=65532 --regid=65532 --clear-groups test -r "$USERS_FILE"
sudo setpriv --reuid=65532 --regid=65532 --clear-groups test -r "$CONFIG_FILE"
sudo setpriv --reuid=65532 --regid=65532 --clear-groups test -w "$DATA_DIRECTORY"
```

Expected data mode/owner is `65532:65532 700`; ancestors must allow UID 65532
traversal. Grants change metadata only; the configuration must be readable by
UID 65532 with no other `lorebayd` writing this data. Create the certificate directory:

```bash
sudo install -d -m 0700 "$CERTIFICATE_DIRECTORY" "$CERTIFICATE_DIRECTORY/pair-initial"
sudo install -m 0600 /srv/inputs/certificate.pem "$CERTIFICATE_DIRECTORY/pair-initial/certificate.pem"
sudo install -m 0600 /srv/inputs/key.pem "$CERTIFICATE_DIRECTORY/pair-initial/key.pem"
sudo ln -s pair-initial "$CERTIFICATE_DIRECTORY/live"
docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml config --quiet
docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml up -d --wait
curl "https://$DOMAIN/readyz"
```

Per-caller rate limits require Docker to preserve client addresses; the userland
proxy, address-specific publishes (such as loopback), or IPv6 clients without Docker
IPv6 collapse callers to the bridge gateway and share one budget (check whether
access log lines start with the bridge gateway). Compose sets no per-source limit in nginx.
The server gives each client address a quarter of its connections and requests, but the gateway
is a trusted proxy with no share: one client behind it can crowd out others. nginx buffers
non-upload bodies and bounds clients by its worker connections. `up --wait` waits for all three services to be healthy (`ps` reports them); all restart unless stopped, and nginx follows `lorebayd`'s DNS address. Use the
same env/file flags for `logs`, `restart` and `down` (retains data). Only nginx serves
HTTPS; access logs omit query strings, preview tokens, loopback `GET /readyz`.
Replace certs with:
```bash
python3 -B deploy/common/replace-certificate.py --domain "$DOMAIN" \
  --certificate /srv/inputs/new.pem --key /srv/inputs/new-key.pem \
  --directory "$CERTIFICATE_DIRECTORY" \
  --container "$(docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml ps -q nginx)"
```

The shared script validates the staged pair and `nginx -t`, reloads, and checks
what nginx serves; failure retains or restores the previous pair. For a nonstandard
host HTTPS port, use `--connect` with nginx's reachable container address on port 443.

## Configuration
All supplied paths are absolute; every bind refuses a missing source.
| Env key | Value |
| --- | --- |
| `HASH_KEY`, `PREVIEWS_GRANT_KEY` | Required 64 lowercase hex characters each: generate once with `openssl rand -hex 32`, share across processes and keep with backups |
| `ORG_SLUG`, `ORG_NAME` | Org slug and name; default `team` and `Our organization` |
| `ACTIONS_KEY` | Web process's Server Actions key; generate with `openssl rand -base64 32` |
| `DOMAIN` | Public DNS name without scheme or port; also nginx's server name |
| `DATA_DIRECTORY` | Existing private local directory, writable by UID 65532 |
| `USERS_FILE` | Existing users file, readable by UID 65532 |
| `CONFIG_FILE` | Absolute path to a copy of `deploy/docker/lorebayd.json` with `server_admins` added, such as `[{"name": "Alice", "username": "alice"}]`; each username must be in the users file |
| `CERTIFICATE_DIRECTORY` | Managed directory with `live` pointing to a certificate pair |
| `HTTPS_PORT` | Published nginx port; default `443` |
| `HTTPS_SUFFIX` | Empty for `443`; otherwise `:<HTTPS_PORT>` for the public origin |

nginx forwards IPs and limits callers; one app budget is raised. Custom API prefixes
update the upload location and device map. Change the
subnet in `compose.yml` and `lorebayd.json` together. nginx's 9 MiB limit fits
8 MiB parts; run `nginx -t`, reload, then `moon run deploy:check`. [Keys](../../services/daemon/README.md#configuration).
