# Upgrades

Startup runs OSS (`lorebay_migration`) and Host (`lorebayd_migration`)
migrations under one lock and transaction. If the database's migration versions
are still supported, startup applies pending migrations in place. If startup
refuses with an incompatible-schema error, preserve the old data and move to a
fresh empty database, empty data directory and unused storage root.

## Upgrade steps (compatible schema)

1. Stop all Lorebay processes and keep them stopped until the new release is
   installed:

   ```bash
   # Native
   systemctl stop lorebay-web lorebay

   # Docker Compose (from the current extracted bundle directory)
   docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml stop
   ```

2. Back up the current database, configured storage root, key file, config and
   users file while services remain stopped. See [Backup and restore](backup.md)
   for what to copy. Do not restart the old services after backing up.

3. Download and verify the new release bundle and archives (`SHA256SUMS`;
   optional `gh attestation verify` requires GitHub CLI):

   - **Native:** save `/etc/lorebay/lorebayd.json`, `/etc/lorebay/web.env`,
     `/etc/nginx/lorebay-tls/`, and your supplied inputs before uninstalling
     (`deploy/native/install.py` refuses to overwrite an installed different
     version). Run `python3 -B deploy/native/install.py uninstall`, extract the
     new release bundle, and install the new version using
     [deploy/native/README.md](../deploy/native/README.md) with the target
     `--version` and matching release archives (`lorebayd` and `lorebay-web`).
     Explicitly start `lorebay` and `lorebay-web` if installing manually.
   - **Docker Compose:** extract the new release bundle so you get its
     `deploy/docker/compose.yml` and matching `deploy/common/` nginx files.
     Check that both `lorebayd` and `web` service entries in `compose.yml`
     reference the target image tag, then validate and start:

     ```bash
     docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml config --quiet
     docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml up -d --wait
     ```

4. Verify both readiness and API discovery:

   ```bash
   curl https://lorebay.example.com/readyz
   curl https://lorebay.example.com/api/v1/discovery
   ```

   If `/readyz` returns `200` but `/api/v1/discovery` returns
   `503 server.restored`, the database is held after matching old store marks;
   see [Backup and restore](backup.md).

## Incompatible schema refusal

Startup refuses before running migrations in two cases:

- **Earlier schema (`MigrationRefusal::EarlierSchema`):** the database holds
  `space_migration`, `seaql_migrations`, `space_artifact`,
  `m20261201_01_create_tenancy`, or `lorebay_migration` without `space_tenant`.
- **Newer build (`MigrationRefusal::NewerBuild`):** `lorebay_migration` lists a
  migration version unknown to this binary.

When starting fresh after an earlier-schema refusal:

1. Preserve the old database, data directory, storage root and key file intact.
2. Select a **new empty data directory** and an **unused storage root**
   (`storage.root` / S3 prefix or bucket). Replacing only the SQLite file
   inside an existing data directory keeps old restore marks under the same
   storage root and puts the new database into a persistent
   `503 server.restored` hold (this build has no release command).
3. Start the new release and verify `GET /api/v1/discovery` returns `200`.
4. Recreate accounts: with `users_file` set, startup recreates them and ensures
   `server_admins` are org admins; without `users_file`, startup creates missing
   `server_admins` accounts and prints setup links on stdout.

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

Check [configuration.md](configuration.md) (web settings) and
[services/daemon/README.md](../services/daemon/README.md#configuration) (server
settings). Unknown keys refuse startup together; unknown `release.<surface>`
keys log a warning and start.
