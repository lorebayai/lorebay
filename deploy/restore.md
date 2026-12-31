# Restore a database

1. Close the server to requests and stop every Lorebay process that uses the
   installation. On native installs, run `systemctl stop lorebay-web lorebay`.
   On Compose, run
   `docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml stop`.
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
   docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml run --rm --no-deps lorebayd \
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
