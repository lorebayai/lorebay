# Backup and restore

Keep the database, blob storage root, key files and secret configuration keys
together. Without the master key file (`storage.key_file`, default
`<data_directory>/keys`), wrapped keys and stored files cannot be read and
startup or signing-key rotation fails.

## What to back up

| Item | Location | Notes |
| --- | --- | --- |
| SQLite database | `<data_directory>/lorebay.sqlite3` and `lorebay.sqlite3-wal` | Must be on a local filesystem; keep both files together. |
| Blob storage | `<data_directory>/blobs/` or `storage.s3.bucket` | Default local store creates `blobs/` (`0700`); staging uses `<root>/.writes/`. |
| Erasure journal | `storage.s3.journal_bucket` (if set) | S3 bucket under Object Lock compliance mode, >= 42 days default retention. |
| Master key file | `storage.key_file` (default `<data_directory>/keys`) | Regular file, mode `0600`. Readers can forge keys; loss prevents reads and rotation. |
| Secrets and config | `/etc/lorebay/lorebayd.json`, `/etc/lorebay/web.env` or `/srv/lorebay.env`, users file | Preserve `identity.hash_key`, `previews.grant_key`, `ACTIONS_KEY`, and `notifications.unsubscribe_keys`. |

SQLite runs with `journal_mode=WAL` and `synchronous=NORMAL`: a crash of
`lorebayd` keeps committed writes, but a sudden power loss can lose the latest
saved writes.

## Back up a SQLite installation

1. Stop all Lorebay processes:

   ```bash
   # Native
   systemctl stop lorebay-web lorebay

   # Docker Compose
   docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml stop
   ```

2. Copy the data directory (preserving `lorebay.sqlite3`, any
   `lorebay.sqlite3-wal`, `blobs/` and `keys`) along with your configuration
   and users file to backup storage, keeping permissions restrictive (`0700`
   directories, `0600` files).

3. Start the services again:

   ```bash
   # Native
   systemctl start lorebay lorebay-web

   # Docker Compose
   docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml up -d --wait
   ```

## Restore a database

1. Stop all Lorebay processes using the installation:

   ```bash
   # Native
   systemctl stop lorebay-web lorebay

   # Docker Compose
   docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml stop
   ```

2. Move the current SQLite files aside together, including any `-wal` and
   `-shm` files. Restore `lorebay.sqlite3` and its matching `-wal` (if any)
   from the backup. Preserve the current blob store, including its restore
   marks, and keep the key files needed to read it. If restoring the whole data
   directory, keep a separate copy of surviving blobs, marks and keys. Set the
   restored SQLite files' owner to `lorebay` (native) or UID `65532` (Compose),
   writable by that user.

3. Run `restore hold` against the restored database while services stay
   stopped, until it prints a hold ID (do this even if you restored the entire
   data directory):

   ```bash
   # Native
   cd /opt/lorebay
   runuser -u lorebay -- /opt/lorebay/lorebayd restore hold --config /etc/lorebay/lorebayd.json

   # Docker Compose
   docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml run --rm --no-deps lorebayd \
     restore hold --config /etc/lorebay/lorebayd.json
   ```

4. Start the services in the hold. Health probes (`/healthz`, `/readyz`) pass
   and application requests return `503 server.restored` (`exit_code: 8`).

5. Inspect the hold with the same configuration:

   ```bash
   # Native
   runuser -u lorebay -- /opt/lorebay/lorebayd restore status --config /etc/lorebay/lorebayd.json

   # Docker Compose
   docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml run --rm --no-deps lorebayd \
     restore status --config /etc/lorebay/lorebayd.json
   ```

   `restore status` prints the hold ID, estimated restore point, newest mark,
   erasure journal presence, count of newer objects, live sign-ins and waiting
   sends.

## Hold and journal behavior

- The restore hold persists across restarts. **This build has no command to
  release a restore hold.**
- On startup, Lorebay re-applies the erasure journal before checking restore
  marks. It refuses a journal mark older than 41 days (or older than a shorter
  lock minus 1 day).
- If restore marks cannot be listed at startup, the server answers health
  probes and exits after `capacity.advanced.retry_after.outage` (default `5s`)
  so the service manager can retry.
- `storage.restore_mark` publishes restore marks on work processes every
  `history.advanced.restore_mark_every` (default `10s`, range `1s`–`5m`).
