# Upgrades

This build refuses to start against a database written by an earlier schema or
a newer build. Moving to a new release requires a fresh empty database.

## Steps (fresh database)

1. Stop all Lorebay processes:

   ```bash
   # Native
   systemctl stop lorebay-web lorebay

   # Docker Compose
   docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml stop
   ```

2. Back up the current data directory, database, blob storage and key files.
   See [Backup and restore](backup.md).

3. Provide an empty database (and a new empty local data directory on native
   installs; `deploy/native/install.py` refuses a non-empty directory and does
   not modify an existing install).

4. Download and verify the new release files or container image:

   ```bash
   VERSION=v0.1.4
   RELEASE="https://github.com/lorebayai/lorebay/releases/download/$VERSION"
   curl -fLO "$RELEASE/lorebay-deploy.tar.gz"
   curl -fLO "$RELEASE/SHA256SUMS"
   grep '  lorebay-deploy.tar.gz$' SHA256SUMS | sha256sum -c -
   gh attestation verify lorebay-deploy.tar.gz --repo lorebayai/lorebay
   ```

   On Docker Compose, update the image tag in `compose.yml` or pull the
   verified image, then verify with:

   ```bash
   docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml config --quiet
   ```

5. Start the new release and verify readiness:

   ```bash
   # Native
   systemctl status lorebay lorebay-web nginx
   curl https://lorebay.example.com/readyz

   # Docker Compose
   docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml up -d --wait
   curl https://lorebay.example.com/readyz
   ```

## Schema checks at startup

Startup runs OSS (`lorebay_migration`) and Host (`lorebayd_migration`)
migrations under one lock and transaction:

- **Earlier schema (`MigrationRefusal::EarlierSchema`):** refused when the
  database contains `space_migration`, `seaql_migrations`, `space_artifact`,
  `m20261201_01_create_tenancy`, or `lorebay_migration` without `space_tenant`.
  `lorebayd` prints an error instructing you to start with an empty SQLite or
  Postgres database.
- **Newer build (`MigrationRefusal::NewerBuild`):** refused when
  `lorebay_migration` contains a migration version unknown to this binary.

## Accounts after recreating the database

- With `users_file` set, startup recreates accounts from the file and ensures
  every username in `server_admins` is an org admin.
- Without `users_file`, accounts live in the database. On an empty database,
  startup creates missing `server_admins` accounts and prints setup links on
  stdout for each admin without a password or live link.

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
settings). Unknown configuration keys refuse startup together; unknown
`release.<surface>` keys log a warning and still start.
