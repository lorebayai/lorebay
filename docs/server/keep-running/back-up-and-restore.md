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
| Host config & secrets | Native: `/etc/lorebay/lorebayd.json`, `/etc/lorebay/web.env`, host `--users` input (for example `/srv/inputs/users.yaml`). Compose: `/srv/lorebay/server/lorebay.env`, `SETTINGS_DIRECTORY` (for example `/srv/lorebay/server/settings/lorebayd.json`, plus optional `users.yaml` inside it) | Preserve `identity.hash_key`, `previews.grant_key`, `ACTIONS_KEY` and `notifications.unsubscribe_keys`. On native, `/run/credentials/lorebay.service/users` is a runtime credential that disappears on stop; back up the `--users` input file instead. On Compose, `/etc/lorebay/lorebayd.json` is the container path. |

SQLite runs with `journal_mode=WAL` and `synchronous=NORMAL`: a process crash
keeps committed writes, while a sudden power loss can lose the latest saved
writes.

## What is supported

- **SQLite backup:** stop all Lorebay processes (`systemctl stop lorebay-web
  lorebay` on native, or `docker compose --env-file
  /srv/lorebay/server/lorebay.env -f
  /srv/lorebay/server/release/deploy/docker/compose.yml stop` on Compose), copy
  every configured item above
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
  [Restore a database](#restore-a-database) for the restore commands.
- **Restore marks:** `storage.restore_mark` publishes marks every
  `history.advanced.restore_mark_every` (default `10s`, range `1s`–`5m`). On
  startup, Lorebay re-applies the erasure journal (refusing a mark older than
  41 days, or a shorter lock minus 1 day) before checking restore marks. If
  marks cannot be listed, the server answers health probes and exits after
  `capacity.advanced.retry_after.outage` (default `5s`) for retry.

## Restore a database

1. Close the server to requests and stop every Lorebay process that uses the
   installation. On native installs, run `systemctl stop lorebay-web lorebay`.
   On Compose, run `docker compose --env-file /srv/lorebay/server/lorebay.env
   -f /srv/lorebay/server/release/deploy/docker/compose.yml stop`.
2. Where the blob store keeps an erasure journal, verify that it holds every
   erasure made since the backup; if it does not, start again from a complete
   journal. Without a journal, anything erased since the backup returns.
3. Set the current SQLite files aside together, including any `-wal` and
   `-shm` files. Restore the database alone (`lorebay.sqlite3` and its matching
   WAL, if any) where the blob store files survive, including restore marks and
   the key files needed to read them. If you must restore the whole directory,
   keep a separate copy of any surviving blobs, marks, and keys. Set the
   restored SQLite files' owner to `lorebay` on a native install or UID `65532`
   on Compose, and make them writable by that user.
4. Run the hold command for your installation against the restored database
   before starting. Do this even if you restored the entire data directory.
   Keep the services stopped until the command prints a hold ID.

   **Native installation**

   ```bash
   cd /opt/lorebay
   runuser -u lorebay -- /opt/lorebay/lorebayd restore hold --config /etc/lorebay/lorebayd.json
   ```

   **Docker Compose installation**

   ```bash
   docker compose --env-file /srv/lorebay/server/lorebay.env \
     -f /srv/lorebay/server/release/deploy/docker/compose.yml \
     run --rm --no-deps lorebayd \
     restore hold --config /etc/lorebay/lorebayd.json
   ```

5. Start the services in the hold. Health probes pass and application requests
   return `503 server.restored`. Use `restore status` with the same
   configuration to inspect the hold. Before releasing, check by account ID
   that each configured admin name refers to the person meant, and copy
   operator act records and message marks from the replaced database whenever
   it survives; if it is lost, run no message started before the restore again.
6. Run `restore release <hold_id>` with the same configuration to end all
   sessions, sign-ins, personal tokens, and unused links, cancel waiting
   operator acts, close waiting deliveries unsent, mark due request reminders
   as made, delay queued byte deletes for `files.advanced.keep_after_restore`
   (35 days by default; set it to cover the full backup lifetime), and lift the
   hold. Re-running the same command after an interruption finishes publishing
   the release mark and prints the hold ID again.
7. Restart all held services after `restore release` succeeds and before
   reopening traffic; already running held processes keep returning `503`
   until restarted.
8. After releasing, tell everyone that work since the backup is lost and ask
   Owners to check their people. Redo any account stops and allowlist removals
   made since the backup.
