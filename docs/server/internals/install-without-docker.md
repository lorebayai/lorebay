# Install without Docker

**Applies to:** Self-hosted only.

Run Lorebay directly on a Linux host with systemd and nginx, or run the
standalone release archives yourself. For the standard Docker Compose setup,
see [Install](../set-up/install.md).

Both methods run two processes behind nginx: `lorebayd` (Web API, MCP tools,
jobs and web proxy) and the web process (`apps/app/server.js`, where people
approve agent asks). Without `web_process_url`, agent asks for approval are
refused.

## Native (Debian 12 or Ubuntu 26.04)

Requirements: `x86_64` host, systemd as PID 1, root access, Python 3.11+,
`curl`, `openssl`, `ca-certificates`, `tar`, `gzip`, `coreutils`, and
root-owned Node.js 26 on `PATH` for all users (`libatomic1` required). Dedicated
trusted-user hosts only: any local process can reach `lorebayd` on loopback
without nginx caller limits.

1. Download and check the release bundle and `lorebayd` archive as root:

   ```bash
   apt-get update
   apt-get install -y python3 curl openssl ca-certificates tar gzip coreutils
   VERSION=v0.1.4
   RELEASE="https://github.com/lorebayai/lorebay/releases/download/$VERSION"
   curl -fLO "$RELEASE/lorebay-deploy.tar.gz"
   curl -fLO "$RELEASE/SHA256SUMS"
   grep '  lorebay-deploy.tar.gz$' SHA256SUMS | sha256sum -c -
   tar -xzf lorebay-deploy.tar.gz
   ARCHIVE=lorebayd-x86_64-unknown-linux-musl.tar.gz
   curl -fL --proto '=https' --proto-redir '=https' -O "$RELEASE/$ARCHIVE"
   grep -E "^[a-fA-F0-9]{64} [ *]$ARCHIVE$" SHA256SUMS | sha256sum -c -
   mkdir release && tar -xzf "$ARCHIVE" -C release lorebayd
   ```

2. Hash an initial password from `/srv/inputs/password.txt` (`0600`), write
   `/srv/inputs/users.yaml` (see [Users file](#users-file)), remove the
   password file, and supply your TLS certificate and unencrypted key:

   ```bash
   ./release/lorebayd hash-password < /srv/inputs/password.txt
   ```

3. Run the native installer with a persistent local data directory (empty or
   missing, outside `/tmp` and `/var/tmp`) and verify readiness:

   ```bash
   python3 -B deploy/native/install.py install --version "$VERSION" \
     --domain lorebay.example.com --org-slug team --org-name Team \
     --users /srv/inputs/users.yaml --certificate /srv/inputs/certificate.pem \
     --key /srv/inputs/key.pem --data /srv/lorebay-data --admin alice
   systemctl status lorebay lorebay-web nginx
   curl https://lorebay.example.com/readyz
   ```

Managed files: `/etc/lorebay/lorebayd.json` (`root:lorebay`, `0640`),
`/etc/lorebay/web.env` (`root:root`, `0600`), `/etc/nginx/lorebay-tls/`
(`0700`, key `0600`), `lorebay.service` and `lorebay-web.service`. Loopback
ports `8080`–`8083` must be free.

Replace the certificate or uninstall (keeps data and supplied inputs; removes
config, TLS copies, units and the `lorebay` account):

```bash
python3 -B /opt/lorebay/deploy/common/replace-certificate.py \
  --domain lorebay.example.com --certificate /srv/inputs/new.pem \
  --key /srv/inputs/new-key.pem
python3 -B deploy/native/install.py uninstall
```

## Standalone archives

Release assets include static Linux `lorebayd` archives for both
architectures and a separate `x86_64` web archive:

- `lorebayd-x86_64-unknown-linux-musl.tar.gz` or
  `lorebayd-aarch64-unknown-linux-musl.tar.gz`
- `lorebay-web-x86_64-unknown-linux-gnu.tar.gz` (`x86_64` only; requires
  Node.js 26)
- `SHA256SUMS`

1. Verify checksums with `sha256sum -c`, then extract `lorebayd` and the web
   archive into dedicated directories.
2. Write `lorebayd.json` (and optional dotenv file) with private listeners
   (`listen_address`, `internal_listen_address`, `render_listen_address`),
   `bases.web` (and `bases.api`/`bases.mcp` if customized) matched to the public
   HTTPS URLs served by nginx, `web_process_url` pointing at the web process,
   `database_url`, `data_directory`, `identity.hash_key`, `server_admins` and
   optional `users_file`.
3. From the extracted `web/` subdirectory, start the web process with
   `HOSTNAME`, `PORT`, `WEB__BASES__WEB`, `WEB__BASES__API`,
   `WEB__BASES__MCP`, `WEB__API__URL`, `WEB__PROXY__TRUSTED_HOPS` and
   `NEXT_SERVER_ACTIONS_ENCRYPTION_KEY`:

   ```bash
   cd /path/to/extracted/web
   node apps/app/server.js
   ```

4. Start `lorebayd` with your config (and optional `--dotenv`):

```bash
/path/to/lorebayd --config /path/to/lorebayd.json --dotenv /path/to/lorebayd.env
```

## Users file

A YAML list or JSON array of `username` and Argon2id PHC `password_hash`
entries from `lorebayd hash-password` (all hashes share Argon2 parameters).
See [deploy/README.md](../../../deploy/README.md#usage) for username rules and
collision checks.

## Process roles, local SSH access and IP addresses

- **Roles (`roles`):** default `["serve", "work"]` runs all listeners and jobs
  in one process (required for SQLite). Split roles require Postgres with both
  `jobs.leases` and `live.bus` set to `postgres`.
- **Local SSH access (native):** setting `bases.web` and all three
  `WEB__BASES__*` keys to `http://127.0.0.1:8080` (keeping `/api` and `/mcp`),
  restarting both services, and forwarding port `8080` over SSH lets you reach
  a native install locally. Changing origins invalidates tokens; restore HTTPS
  and restart both services when finished.
- **Non-loopback IP addresses:** `bases.*` requires `https://` everywhere
  except loopback HTTP (`localhost`, `127.0.0.0/8`, `::1`).
  `lorebay-server`, `deploy/native/install.py` and
  `deploy/common/replace-certificate.py` require a lowercase DNS domain name.
- **Configuration:** server and renderer keys, and the web's list sizes,
  waits and delays, are in
  [All settings](../../reference/server-owners/configuration.md).
