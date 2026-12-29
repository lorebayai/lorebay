# Install

Run Lorebay with two processes behind nginx: `lorebayd` (Web API, MCP tools,
jobs and web proxy) and the web process (`apps/app/server.js`, where people
approve agent asks). Without the web process (`web_process_url` unset), agent
asks for approval are refused.

## Native (Debian 12 or Ubuntu 26.04)

Requirements: x86_64 host, systemd as PID 1, root access, Python 3.11+, and
root-owned Node.js 26 on `PATH` for all users (from nodejs.org with
`tar --no-same-owner` and `libatomic1`). Dedicated trusted-user hosts only:
any local process can reach `lorebayd` on loopback without nginx caller limits.

1. Install prerequisites, download release files, verify checksums, and hash
   the initial password (stored in `/srv/inputs/password.txt`, mode `0600`):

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

2. Write `/srv/inputs/users.yaml` using that hash (see [Users file](#users-file)),
   remove `/srv/inputs/password.txt`, and place your TLS certificate and
   unencrypted key at `/srv/inputs/certificate.pem` and `/srv/inputs/key.pem`.

3. Run the installer with an empty or missing local data path outside `/tmp`
   and `/var/tmp`, then verify services and readiness:

   ```bash
   python3 -B deploy/native/install.py install --version "$VERSION" \
     --domain lorebay.example.com --org-slug team --org-name Team \
     --users /srv/inputs/users.yaml \
     --certificate /srv/inputs/certificate.pem --key /srv/inputs/key.pem \
     --data /srv/lorebay-data --admin alice
   systemctl status lorebay lorebay-web nginx
   journalctl -u lorebay -u lorebay-web
   curl https://lorebay.example.com/readyz
   ```

- Optional flags: `--archives "$PWD"` reuses root-owned
  `lorebayd-x86_64-unknown-linux-musl.tar.gz`,
  `lorebay-web-x86_64-unknown-linux-gnu.tar.gz` and `SHA256SUMS` (no group or
  other write permissions on files or ancestors); `--release-url` picks an HTTPS
  mirror. `--org-slug` and `--org-name` default to `team` and `Our organization`.
- Loopback ports `8080`–`8083` must be free. Paths must be absolute and use
  only `[A-Za-z0-9_./-]`.
- Managed files: `/etc/lorebay/lorebayd.json` (`root:lorebay`, `0640`),
  `/etc/lorebay/web.env` (`root:root`, `0600`), `/etc/nginx/lorebay-tls/`
  (`0700`, key `0600`), `lorebay.service`, `lorebay-web.service`.
- Uninstall (keeps data directory and supplied inputs, removes service account):

  ```bash
  python3 -B deploy/native/install.py uninstall
  ```

## Docker Compose

Requirements: x86_64 Linux, Docker with Compose, Python 3.11+, OpenSSL, curl,
coreutils and util-linux. Both `lorebayd` and `web` run from one image as
UID/GID `65532` and publish no ports; nginx terminates HTTPS.

1. Download the bundle, verify checksums and optional attestations, and hash
   the initial password:

   ```bash
   mkdir -p /srv/lorebay && cd /srv/lorebay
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

2. Edit `/srv/lorebay.env` (`DOMAIN=lorebay.example.com`, paths, and secrets
   generated with `openssl rand -hex 32` for `HASH_KEY` and `PREVIEWS_GRANT_KEY`
   and `openssl rand -base64 32` for `ACTIONS_KEY`). Add `server_admins` to
   `/srv/inputs/lorebayd.json`, for example `[{"name": "Alice", "username": "alice"}]`.

3. Set ownership for UID `65532`, install the initial certificate pair,
   validate Compose, start, and check readiness:

   ```bash
   set -a; . /srv/lorebay.env; set +a
   sudo chown 65532:65532 "$DATA_DIRECTORY" "$USERS_FILE"
   sudo chmod 0700 "$DATA_DIRECTORY"
   sudo chmod 0400 "$USERS_FILE"
   sudo install -d -m 0700 "$CERTIFICATE_DIRECTORY" "$CERTIFICATE_DIRECTORY/pair-initial"
   sudo install -m 0600 /srv/inputs/certificate.pem "$CERTIFICATE_DIRECTORY/pair-initial/certificate.pem"
   sudo install -m 0600 /srv/inputs/key.pem "$CERTIFICATE_DIRECTORY/pair-initial/key.pem"
   sudo ln -s pair-initial "$CERTIFICATE_DIRECTORY/live"
   docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml config --quiet
   docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml up -d --wait
   curl "https://$DOMAIN/readyz"
   ```

See [deploy/docker/README.md](../deploy/docker/README.md) for all env keys and
ownership verification checks.

## Users file

A YAML list or JSON array of `username` and Argon2id PHC `password_hash`
entries from `lorebayd hash-password` (all hashes must share Argon2 parameters):

```yaml
- username: alice
  password_hash: '$argon2id$v=19$m=19456,t=2,p=1$...'
```

Usernames must be unique, 1–63 lowercase ASCII letters, digits or hyphens,
starting and ending with a letter or digit, and must not match reserved names,
new UUID-shaped IDs, or existing/retained namespace slugs (including `team`).
See [deploy/README.md](../deploy/README.md#usage) for full rules.

## Process roles and loopback access

- **Roles (`roles`):** default `["serve", "work"]` runs Public, Internal and
  Render listeners plus background jobs in one process (required for SQLite).
  Splitting `serve` and `work` across processes requires Postgres with both
  `jobs.leases` and `live.bus` set to `postgres`.
- **Bare IP and loopback access:** `bases.*` requires `https://` everywhere
  except loopback HTTP (`localhost`, `127.0.0.0/8`, `::1`). Both
  `deploy/native/install.py` and `deploy/common/replace-certificate.py` require
  a lowercase DNS domain name (no bare IP, scheme or port). For loopback-only
  access on a native install, set `bases.web` in `/etc/lorebay/lorebayd.json`
  and all three `WEB__BASES__*` keys in `/etc/lorebay/web.env` to
  `http://127.0.0.1:8080` (keeping `/api` and `/mcp`), restart `lorebay` and
  `lorebay-web`, and forward port `8080` over SSH. Changing origins
  invalidates tokens; restore HTTPS and restart both services when done.
- **Configuration:** web keys are in [configuration.md](configuration.md);
  server keys are in [services/daemon/README.md](../services/daemon/README.md#configuration).
