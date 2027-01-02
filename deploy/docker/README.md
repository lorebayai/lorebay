# Docker deployment

Run one Lorebay server with Docker Compose on `x86_64` Linux. nginx serves
HTTPS; `lorebayd` and its web process share one image, run as UID/GID `65532`,
and publish no port. For standard installation, use `lorebay-server` in
[Install](../../docs/server/set-up/install.md).

## Usage

For a manual Compose setup, install Docker with Compose, Python 3.11+, OpenSSL,
curl, coreutils and util-linux. Download and verify `lorebay-deploy.tar.gz` and
`SHA256SUMS`, unpack into `/srv/lorebay/releases/<version>`, symlink
`/srv/lorebay/server/release` to it, prepare `/srv/lorebay/server/lorebay.env`
from `deploy/docker/example.env` (`0600`), and prepare
`/srv/lorebay/server/settings/lorebayd.json` from `deploy/docker/lorebayd.json`
(`0644`, with `server_admins` and optional `org` / `users_file`):

```bash
mkdir -p /srv/lorebay/server/settings /srv/lorebay/server/data
ln -sfn /srv/lorebay/releases/v0.1.4 /srv/lorebay/server/release
install -m 0600 deploy/docker/example.env /srv/lorebay/server/lorebay.env
install -m 0644 deploy/docker/lorebayd.json /srv/lorebay/server/settings/lorebayd.json
chown 65532:65532 /srv/lorebay/server/data && chmod 0700 /srv/lorebay/server/data
```

Compose disables automatic creation for all bind mounts; ancestors must allow
UID `65532` traversal. Create the certificate directory (`0700`, `live` symlink
to `pair-initial`), validate, and start:

```bash
docker compose --env-file /srv/lorebay/server/lorebay.env -f /srv/lorebay/server/release/deploy/docker/compose.yml config --quiet
docker compose --env-file /srv/lorebay/server/lorebay.env -f /srv/lorebay/server/release/deploy/docker/compose.yml up -d --wait
curl "https://$DOMAIN/readyz"
```

Include `-f deploy/docker/acme.yml` when nginx serves Let's Encrypt HTTP-01
challenges from `/srv/lorebay/acme` on port `80`. Docker must preserve client
addresses for rate limits. Compose sets no per-source nginx limit; only nginx
serves HTTPS. Follow
[back-up-and-restore](../../docs/server/keep-running/back-up-and-restore.md)
to restore from a backup, and [HTTPS](../../docs/server/set-up/https.md) to
replace certificates.

## Configuration

All supplied paths are absolute; every bind refuses a missing source.

| Env key | Value |
| --- | --- |
| `HASH_KEY`, `PREVIEWS_GRANT_KEY` | Required 64 lowercase hex characters each: generate once with `openssl rand -hex 32` |
| `ACTIONS_KEY` | Web process's Server Actions key; generate with `openssl rand -base64 32` |
| `DOMAIN` | Public DNS name without scheme or port; also nginx's server name |
| `DATA_DIRECTORY` | Existing private local directory, writable by UID `65532` |
| `SETTINGS_DIRECTORY` | Read-only folder mounted at `/etc/lorebay` holding `lorebayd.json` (`0644`) and optional `users.yaml` (`0444`, or `0400` owned by `65532`) |
| `CERTIFICATE_DIRECTORY` | Managed directory with `live` pointing to a certificate pair |
| `HTTPS_PORT` | Published nginx port; default `443` |
| `HTTPS_SUFFIX` | Empty for `443`; otherwise `:<HTTPS_PORT>` for the public origin |

Set `org.slug` and `org.name` inside `lorebayd.json` (default `team` and `Our
organization`; see
[settings](../../docs/reference/server-owners/configuration.md#org-and-people)).
nginx forwards IPs, limits callers, caps uploads at `9m` and general bodies at
`11m`, and logs redacted paths. Run `moon run deploy:check` after edits.
