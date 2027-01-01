# Install

Run Lorebay with two processes behind nginx: `lorebayd` (Web API, MCP tools,
jobs and web proxy) and the web process (`apps/app/server.js`, where people
approve agent asks). Without `web_process_url`, agent asks for approval are
refused.

## Native (Debian 12 or Ubuntu 26.04)

Requirements: x86_64 host, systemd as PID 1, root access, Python 3.11+, and
root-owned Node.js 26 on `PATH` for all users (see prerequisites and full
commands in [deploy/native/README.md](../../../deploy/native/README.md)). Dedicated
trusted-user hosts only: any local process can reach `lorebayd` on loopback
without nginx caller limits.

Summary of steps (follow [deploy/native/README.md](../../../deploy/native/README.md)
for the complete commands):

1. Install packages, download `lorebay-deploy.tar.gz`,
   `lorebayd-x86_64-unknown-linux-musl.tar.gz` and `SHA256SUMS`, and verify
   checksums. Optional attestation verification requires GitHub CLI (`gh`).
2. Hash the initial password with `lorebayd hash-password`, write
   `/srv/inputs/users.yaml`, remove the plaintext password input, and supply a
   TLS certificate and unencrypted key.
3. Run `python3 -B deploy/native/install.py install` with a persistent local
   folder, not a temporary one (empty or missing, for example
   `/srv/lorebay-data`), then check `systemctl status` and
   `curl https://lorebay.example.com/readyz`.

Managed files: `/etc/lorebay/lorebayd.json` (`root:lorebay`, `0640`),
`/etc/lorebay/web.env` (`root:root`, `0600`), `/etc/nginx/lorebay-tls/`
(`0700`, key `0600`), `lorebay.service` and `lorebay-web.service`. Loopback
ports `8080`–`8083` must be free. Uninstall with
`python3 -B deploy/native/install.py uninstall` (keeps data and supplied
inputs; removes config, TLS copies, units and the `lorebay` account).

## Docker Compose

Requirements: x86_64 Linux, Docker with Compose, Python 3.11+, OpenSSL, curl,
coreutils and util-linux. Both `lorebayd` and `web` share one image as
UID/GID `65532` and publish no ports; nginx terminates HTTPS.

Summary of steps (follow [deploy/docker/README.md](../../../deploy/docker/README.md)
for the complete commands and ownership checks):

1. Download and verify `lorebay-deploy.tar.gz` and `SHA256SUMS` (optional
   `gh attestation verify` requires GitHub CLI).
2. Hash the initial password via the release container image. On the host,
   create `USERS_FILE` with that hash (see [Users file](#users-file)), remove
   the plaintext password file, create an empty local `DATA_DIRECTORY`, and copy
   `deploy/docker/example.env` to `/srv/lorebay.env` and
   `deploy/docker/lorebayd.json` to `/srv/inputs/lorebayd.json`.
   Compose disables automatic creation for all bind mounts.
3. Put `DOMAIN=lorebay.example.com`, the host paths, and generated secrets
   (`HASH_KEY` and `PREVIEWS_GRANT_KEY` from `openssl rand -hex 32`;
   `ACTIONS_KEY` from `openssl rand -base64 32`) in `/srv/lorebay.env` (`0600`).
   Add only `server_admins` (using a username present in `USERS_FILE`) to
   `CONFIG_FILE` (`0644`); keep secrets out of that JSON file.
4. Set ownership to `65532:65532` (`0700` on `DATA_DIRECTORY`, `0400` on
   `USERS_FILE`), install the TLS certificate pair under
   `$CERTIFICATE_DIRECTORY/live`, validate with `config --quiet`, start with
   `up -d --wait`, and check `https://lorebay.example.com/readyz`.

## Standalone archives

Release assets include static Linux `lorebayd` archives for both
architectures and a separate x86_64 web archive:

- `lorebayd-x86_64-unknown-linux-musl.tar.gz` or
  `lorebayd-aarch64-unknown-linux-musl.tar.gz`
- `lorebay-web-x86_64-unknown-linux-gnu.tar.gz` (x86_64 only; requires Node.js 26)
- `SHA256SUMS`

1. Verify checksums with `sha256sum -c` (optional `gh attestation verify`
   requires GitHub CLI), then extract `lorebayd` and the web archive into
   dedicated directories.
2. Write `lorebayd.json` (and optional dotenv file) with private listeners
   (`listen_address`, `internal_listen_address`, `render_listen_address`),
   `bases.web` (and `bases.api`/`bases.mcp` if customized) matched to the public
   HTTPS URLs served by nginx (default `http://127.0.0.1:8080` would advertise
   loopback in discovery and admin setup links), `web_process_url` pointing at
   the web process, `database_url`, `data_directory`, `identity.hash_key`,
   `users_file` (or database accounts) and `server_admins`.
3. From the extracted `web/` subdirectory, start the web process with
   `HOSTNAME`, `PORT`, `WEB__BASES__WEB`, `WEB__BASES__API`,
   `WEB__BASES__MCP` (matching `lorebayd`'s public bases), `WEB__API__URL`
   (pointing at `lorebayd`'s Internal listener), `WEB__PROXY__TRUSTED_HOPS` and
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
  a native install locally. nginx still listens on port `443` for the
  configured domain and proxies to the same single-origin daemon, so restrict
  external port `443` ingress if you need isolation. Changing origins
  invalidates tokens; restore HTTPS and restart both services when finished.
- **Non-loopback IP addresses:** `bases.*` requires `https://` everywhere
  except loopback HTTP (`localhost`, `127.0.0.0/8`, `::1`). Serving over a
  non-loopback IP needs aligned HTTPS `bases.*` and `WEB__BASES__*`, a TLS
  endpoint whose certificate covers the IP, and routing compatible with IP
  clients. Shipped `deploy/native/install.py` and
  `deploy/common/replace-certificate.py` require a lowercase DNS domain name
  (checked with `openssl x509 -checkhost` and nginx `$ssl_server_name`/`$host`
  rules), so they cannot be used unchanged for bare IPs.
- **Configuration:** server and renderer keys, and the web's list sizes,
  waits and delays, are in [configuration.md](../../reference/server-owners/configuration.md).
