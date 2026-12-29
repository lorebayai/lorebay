# Backup and restore

Keep the database, configured storage root, master key file and secret
configuration values together. Without the master key file (`storage.key_file`,
default `<data_directory>/keys`), wrapped keys and stored files cannot be read
and startup or signing-key rotation fails.

> Without an erasure journal (local disk storage has none), restoring an older
> database can lose erasures made after the backup point, and recovery ends in
> a persistent hold with no release command in this build.

## What to back up

Resolve the actual paths in your configuration rather than assuming every item
lives in one directory. The stock layout places SQLite, `blobs/` and `keys`
under `<data_directory>`, but `database_url`, `storage.path` and
`storage.key_file` can point elsewhere, and S3 stores objects remotely.

| Item | Stock / configured location | Notes |
| --- | --- | --- |
| SQLite database | `database_url` (stock: `<data_directory>/lorebay.sqlite3` and `lorebay.sqlite3-wal`) | Must be on a local filesystem; copy both files together while stopped. |
| Postgres database | `database_url` | Take a consistent PostgreSQL backup using your PostgreSQL tooling. |
| Blob storage | `storage.path` (stock: `<data_directory>/blobs/`) or `storage.s3.bucket` | Staging uses `<root>/.writes/`. Back up remote buckets separately. |
| Erasure journal | `storage.s3.journal_bucket` (if set) | S3 bucket under Object Lock compliance mode, >= 42 days default retention. |
| Master key file | `storage.key_file` (stock: `<data_directory>/keys`) | Regular file, mode `0600`, holding all masters needed to unwrap keys. |
| Host config & secrets | Native: `/etc/lorebay/lorebayd.json`, `/etc/lorebay/web.env`, users file. Compose: `/srv/lorebay.env`, host `CONFIG_FILE`, host `USERS_FILE` | Preserve `identity.hash_key`, `previews.grant_key`, `ACTIONS_KEY` and `notifications.unsubscribe_keys`. (On Compose, `/etc/lorebay/lorebayd.json` is the path inside the container.) |

SQLite runs with `journal_mode=WAL` and `synchronous=NORMAL`: a process crash
keeps committed writes, while a sudden power loss can lose the latest saved
writes.

## Back up while stopped

1. Stop all Lorebay processes:

   ```bash
   # Native
   systemctl stop lorebay-web lorebay

   # Docker Compose (from the extracted bundle directory)
   docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml stop
   ```

2. Copy each configured item above (actual SQLite file and matching `-wal` or
   consistent Postgres backup, configured blob storage root, master key file
   with all masters, host config files, env file and users file). Keep
   restrictive permissions (`0700` directories, `0600` files).

3. If you are not upgrading, start the services again (`systemctl start lorebay
   lorebay-web` on native, or `docker compose --env-file /srv/lorebay.env -f
   deploy/docker/compose.yml up -d --wait` on Compose).

## Check pending erasures before restoring

Replay reads only external erasure journal entries and does nothing on local
disk storage. When `storage.s3.journal_bucket` is configured:

1. Close external traffic and stop writers.
2. Query the **current** database (before replacing it) for rows in
   `erasure_entries` where `journaled_at IS NULL`.
3. If any pending rows exist, let the old installation finish appending them in
   isolation, stop all processes again, and recheck until zero rows remain
   before replacing the database.

## Restore a database

Follow the full command sequence in
[deploy/README.md](../deploy/README.md#restore-a-database):

1. Stop all Lorebay processes.
2. Move the current SQLite files (`-wal` and `-shm` included) aside together
   and restore the backup database (with its matching `-wal`, if any). Preserve
   the current blob store, restore marks and master key file. Restore ownership
   and write permissions for every replaced path (`lorebay` on native, UID
   `65532` on Compose).
3. Run `restore hold` while services remain stopped until it prints a hold ID
   (even if you restored the whole data directory).
4. Start the services in the hold. `/healthz` and `/readyz` pass while
   application requests return `503 server.restored` (`exit_code: 8`).
5. Inspect the hold with `restore status` using the same configuration (prints
   hold ID, estimated restore point, newest mark, erasure journal presence,
   newer objects count, live sign-ins and waiting sends).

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
