# Upgrades

In-place upgrades between releases are not supported in this build. Moving to a
new release requires a fresh empty database, a **new empty data directory**, and
an **unused storage root**. The new installation starts **without the old
work**.

## Steps (fresh database)

1. Stop all Lorebay processes and keep them stopped:

   ```bash
   # Native
   systemctl stop lorebay-web lorebay

   # Docker Compose
   docker compose --env-file /srv/lorebay/server/lorebay.env \
     -f /srv/lorebay/server/release/deploy/docker/compose.yml stop
   ```

2. Back up and preserve the old database, data directory, storage root, master
   key file, host configs and users file intact (see
   [Backup and restore](back-up-and-restore.md)). Do not restart the old services or delete
   the preserved set.

3. Download and verify the new release bundle and archives (`SHA256SUMS`;
   optional `gh attestation verify` requires GitHub CLI):

   - **Native:** copy your persistent `--users` input and a protected copy of
     the **active** TLS certificate and key targeted by
     `/etc/nginx/lorebay-tls/live/` outside `/etc/nginx/lorebay-tls/`
     (certificate replacement updates `live` without changing the original
     inputs, and uninstall deletes `/etc/nginx/lorebay-tls/`). Run
     `python3 -B deploy/native/install.py uninstall`, extract the new release
     bundle, and follow
     [Install without Docker](../internals/install-without-docker.md)
     with the target `--version`, matching archives (`lorebayd` and
     `lorebay-web`), the saved active TLS pair, and a **new empty `--data`
     path** (the installer refuses a nonempty directory and does not overwrite
     another installed version).
   - **Docker Compose:** extract the new release bundle so you get its
     `deploy/docker/compose.yml` and matching `deploy/common/` nginx files, and
     confirm both `lorebayd` and `web` image tags match the target release.
     Point `DATA_DIRECTORY` in `/srv/lorebay/server/lorebay.env` at a **new
     empty local directory** (and use an unused `storage.root` / S3 prefix or
     bucket),
     then open a **clean shell** (or refresh exported variables, because shell
     exports override `--env-file`). Follow the fresh-install ownership checks
     and startup commands in
     [deploy/docker/README.md](../../../deploy/docker/README.md) and confirm the
     effective `/data` bind points to the new empty directory owned by
     `65532:65532` with mode `0700` before starting.

4. Verify both readiness and API discovery return HTTP `200`:

   ```bash
   curl -i https://lorebay.example.com/readyz
   curl -i https://lorebay.example.com/api/v1/discovery
   ```

   If `/readyz` returns `200` but `/api/v1/discovery` returns
   `503 server.restored`, the new database saw old restore marks under the same
   storage root and entered a persistent hold (this build has no release
   command).

5. Recreate accounts: with `users_file` set, startup recreates them and ensures
   `server_admins` are org admins; without `users_file` and with
   `org.bootstrap` enabled, startup creates missing `server_admins` accounts
   and prints setup links on stdout.

## Schema checks at startup

Startup runs OSS (`lorebay_migration`) and Host (`lorebayd_migration`)
migrations under one lock and transaction and refuses before running them in
two cases:

- **Earlier schema (`MigrationRefusal::EarlierSchema`):** the database holds
  `space_migration`, `seaql_migrations`, `space_artifact`,
  `m20261201_01_create_tenancy`, or `lorebay_migration` without `space_tenant`.
- **Newer build (`MigrationRefusal::NewerBuild`):** `lorebay_migration` lists a
  migration version unknown to this binary.

Matching migration names do not guarantee compatibility across releases.

## Native nginx and Node.js maintenance

- Existing native installs created with `limit_conn lorebay_connections 200;`
  keep `200` because `install.py` never alters an existing install. In
  `/etc/nginx/conf.d/lorebay.conf`, change `200` to `640`, then run:

  ```bash
  nginx -t && systemctl reload nginx
  ```

- After patching Node.js on a native host, restart `lorebay-web`:

  ```bash
  systemctl restart lorebay-web
  ```

## Configuration changes

Check [configuration.md](../../reference/server-owners/configuration.md) for server and renderer settings,
and the web's list sizes, waits and delays. Unknown keys refuse startup
together; unknown `release.<surface>` keys log a warning and start. Update
older `lorebay` CLI and skill plugin installs before changing a limit they
follow; see [Running well](../../reference/server-owners/configuration.md#running-well).
