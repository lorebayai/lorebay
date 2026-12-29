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
| SQLite database | `database_url` (stock: `<data_directory>/lorebay.sqlite3` and `lorebay.sqlite3-wal`) | Local filesystem only; keep both files together while stopped. |
| Postgres database | `database_url` | Not covered by file-copy backups; use PostgreSQL's own backup tools. |
| Blob storage | `storage.path` (stock: `<data_directory>/blobs/`) or `storage.s3.bucket` | Staging uses `<root>/.writes/`. Back up remote buckets separately. |
| Erasure journal | `storage.s3.journal_bucket` (if set) | S3 bucket under Object Lock compliance mode, >= 42 days default retention. |
| Master key file | `storage.key_file` (stock: `<data_directory>/keys`) | Regular file, mode `0600`, holding all masters needed to unwrap keys. |
| Host config & secrets | Native: `/etc/lorebay/lorebayd.json`, `/etc/lorebay/web.env`, host `--users` input (for example `/srv/inputs/users.yaml`). Compose: `/srv/lorebay.env`, host `CONFIG_FILE`, host `USERS_FILE` | Preserve `identity.hash_key`, `previews.grant_key`, `ACTIONS_KEY` and `notifications.unsubscribe_keys`. On native, `/run/credentials/lorebay.service/users` is a runtime credential that disappears on stop; back up the `--users` input file instead. On Compose, `/etc/lorebay/lorebayd.json` is the container path. |

SQLite runs with `journal_mode=WAL` and `synchronous=NORMAL`: a process crash
keeps committed writes, while a sudden power loss can lose the latest saved
writes.

## What is supported

- **SQLite backup:** stop all Lorebay processes (`systemctl stop lorebay-web
  lorebay` on native, or `docker compose --env-file /srv/lorebay.env -f
  deploy/docker/compose.yml stop` on Compose), copy every configured item above
  keeping restrictive permissions (`0700` directories, `0600` files), and
  restart only if you are not upgrading.
- **Pending erasures:** replay reads only external erasure journal entries
  and does nothing on local disk storage. With `storage.s3.journal_bucket`,
  unappended rows (`erasure_entries.journaled_at IS NULL`) are not replayed
  after replacing the database; restoring while appends are pending is
  unsupported.
- **Restore hold:** this build supports entering a hold (`restore hold`) and
  inspecting it (`restore status`), not releasing it. Health probes pass while
  application requests return `503 server.restored` (`exit_code: 8`). Follow
  [deploy/README.md](../deploy/README.md#restore-a-database) for the restore
  commands.
- **Restore marks:** `storage.restore_mark` publishes marks every
  `history.advanced.restore_mark_every` (default `10s`, range `1s`–`5m`). On
  startup, Lorebay re-applies the erasure journal (refusing a mark older than
  41 days, or a shorter lock minus 1 day) before checking restore marks. If
  marks cannot be listed, the server answers health probes and exits after
  `capacity.advanced.retry_after.outage` (default `5s`) for retry.
