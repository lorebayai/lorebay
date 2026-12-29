# Data and privacy

This page describes what Lorebay stores, how data is sealed and retained, and
what erasure and account deletion remove in code. It makes no legal promise.

## Where data is stored

| Store | Holds |
| --- | --- |
| Database (SQLite or Postgres) | Accounts, sign-ins, namespaces, people, spaces, goals, tasks, Knowledge, requests, file metadata, extracted text records, notifications, jobs, idempotency receipts, rate limits, erasure entries/tombstones/purge rows, scope keys, permanent `operator_act` records ([operator.md](operator.md)) and optional audit events |
| Blob store (`local` or `s3`) | Sealed objects under `<root>/accounts/<id>/photos/` and `<root>/tenants/<id>/{exports,renditions,texts,versions}/` |
| Key file (`storage.key_file`) | JSON (`version: 1`, `current` master UUIDv7, `masters` array of 32-byte keys); regular file, mode no wider than `0600` |
| Erasure journal (`storage.s3.journal_bucket`) | Optional S3-only versioned journal of erasure entries under Object Lock compliance mode with at least 42 days of default retention |
| Client machines | CLI credentials under `LOREBAY_HOME` (`$HOME/.lorebay`), agent shell pointers under `~/.lorebay/agent-shells/`, and plugin data ([antigravity.md](antigravity.md#where-files-are-kept)) |

On local storage, `<data_directory>` and `blobs/` are created with mode
`0700`, and new SQLite files with mode `0600` (WAL mode, `synchronous=NORMAL`).
Local blob reads, listings and deletes never follow symbolic links below
`storage.path`.

Email addresses in `sign_up_allowlist` are stored only as keyed hashes using
`identity.hash_key`. `account_previous_email` holds redacted verified
predecessors until notification retention or account deletion removes them.
When `audit` is `true` (default `false`), `audit_event` stores event metadata
codes only—never free text or secrets—and never records Personal namespaces.

## Sealing and encryption

Blob objects are sealed with AES-256-GCM in 64 KiB frames using a random
per-object salt and location-bound authentication.

Scope keys form a hierarchy:

- Root keys (`account` and `tenant`) are wrapped by the current master key via
  `KeyProvider` (default: `LocalKeyFile`).
- Child keys (`space`, `export`, `record`, `file`, `version`) are wrapped by
  their parent scope key.
- `personal_context` scopes store no key row and are removed directly by purge
  functions.

Token-signing keys are wrapped under the `token_signing` context by the same
`KeyProvider`. Key bytes in memory are zeroed on drop and redacted from debug
output. Rotating the master key adds a new master and updates `current`; older
masters must stay in the key file to unwrap existing keys.

## Retention

Cleanup runs periodically using `history.*` and related settings:

| Setting | Default | What it removes or expires |
| --- | --- | --- |
| `history.changes` | `90d` | Events and Inbox updates |
| `history.audit_log` | `400d` | `audit_event` rows |
| `history.catch_up` | `14d` | Catch-up "new" window |
| `history.advanced.write_replay` | `30d` | `Idempotency-Key` outcomes |
| `history.advanced.email_records` | `90d` | Sent email records (kept while linked event lives) |
| `history.advanced.ended_sign_ins` | `30d` | Ended agent sign-in rows |
| `history.advanced.ended_sessions` | `30d` | Ended or expired browser sessions and history |
| `history.advanced.unused_devices` | `400d` | Idle device rows |
| `history.advanced.old_setup_links` | `30d` | Expired setup links and confirmations |
| `files.export_ready_for` | `7d` | Ready export download files |
| `core.export_record_kept` | `30d` | Export status records after file expiry |
| `capacity.advanced.orphans.delete_after` | `24h` | Unnamed blobs removed by `OrphanScan` (skips `<root>/marks/`) |

Shortening `changes`, `audit_log`, `catch_up`, `ended_sign_ins`,
`ended_sessions`, `unused_devices` or `old_setup_links` deletes older rows on
the next cleanup.

## Erasure and tombstones

Calling `erase` writes permanent tombstones (recording IDs, scope kind, cause
—`deletion`, `erasure` or `removal`—and class `hour` or `day`, never removed
content), removes the erased scope's key row so encrypted descendants cannot
be opened, and queues `purge_rows`.

`PurgeJob` clears queued rows every `capacity.advanced.paces.purge` (`1s`) in
each `work` process and logs overdue deletions past
`history.advanced.deletion_late.first` (`30m`) or `.urgent` (`12h`). When an
S3 erasure journal is configured, `reapply_journal` replays journaled entries
after a database restore and refuses a restore mark older than 41 days (or
older than a shorter lock minus 1 day).

## Account deletion

`DELETE /v1/me/account` refuses users-file accounts (`person.users_file`),
configured Server admins (`server.configured_admin`), stopped accounts and
accounts blocking a goal (`goal.owner_required`). A browser call without
`confirm` returns a `422` preview; confirming requires matching the account
email (or Personal namespace slug when no email is stored), a fresh sign-in
and an `Idempotency-Key`. A CLI call returns `202` with a browser step-up
link.

Immediately on commit, deletion:

- Records the deletion change and journals `auth.account_deletion`.
- Ends recovery, sign-up and email-change account links, open setup links and
  delete-account hand-offs, and deletes password and pending email changes.
- Moves linked outside identities into `account_deletion` (blocking re-sign-in
  while pending) and deletes `account_identity`.
- Deletes pending profile changes and ends open browser sessions
  (`account_deleted`).

The background account-change job then:

1. In each org: erases CLI sign-ins, retains agent sign-in rows marked ended
   with reason `account_deleted`, and removes the person from the org. Past
   org records keep the person's historical name.
2. Deletes the account's Personal namespace (leaving its slugs taken), erases
   its CLI sign-ins, purges its agent sign-ins and journals the erasure.
3. In the final write: deletes refresh token history, sessions, CLI sign-ins,
   devices, ends exports started by the account's people and removes
   `account_person`, deletes `account_previous_email`, `setup_link_confirm`,
   `setup_link`, `appearance`, `hand_off` and the `account` row, then records
   and journals an `account`-scope `deletion` tombstone (`hour` class).
4. Calls `AccountStore::delete` for each saved outside identity, then deletes
   the `account_deletion` and `account_change` rows.

## Org deletion

Deleting an org erases its root `tenant` scope key, records a permanent
tombstone, journals the erasure, ends its sign-ins and queues purge functions
(`auth.tenant_rows`, `tenant.1_accounts` and Core's tenant purges) to remove
tenant rows and blobs.

`audit_event` has no purge function in `lorebay-audit`; existing audit entries
written before deletion expire with `history.audit_log` (`400d`). Records in
`operator_act` are permanent; no retention rule or account deletion removes
them (see [operator.md](operator.md)).
