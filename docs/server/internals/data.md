# Data and privacy

This page describes what Lorebay stores, how data is sealed and retained, and
what erasure and account deletion remove in code. It makes no legal promise.

## Where data is stored

| Store | Holds |
| --- | --- |
| Database (SQLite or Postgres) | Accounts, sign-ins, namespaces, people, spaces, goals, tasks, Knowledge, requests, file metadata, extracted text, Personal context (`space_personal_context.text`), notifications, jobs, idempotency receipts, erasure entries/tombstones/purge rows, scope keys, permanent `operator_act` records ([account-commands.md](account-commands.md)), optional audit events, and rate-limit counters on Postgres |
| Process memory (SQLite) | Rate-limit counters (`MemoryRateLimitStore`, not persisted) |
| Blob store (`local` or `s3`) | Sealed objects under `<root>/accounts/<id>/photos/` and `<root>/tenants/<id>/{exports,renditions,texts,versions}/` |
| Key file (`storage.key_file`) | JSON (`version: 1`, `current` master UUIDv7, `masters` array of 32-byte keys); regular file, mode no wider than `0600` |
| Erasure journal (`storage.s3.journal_bucket`) | Optional S3-only versioned journal of erasure entries under Object Lock compliance mode (>=42-day default retention) |
| Client machines | CLI credentials in `LOREBAY_HOME` (`$HOME/.lorebay`), agent shell pointers in `~/.lorebay/agent-shells/`, and plugin data ([antigravity.md](../../connect/tools/antigravity.md#where-files-are-kept)) |

On local storage, `<data_directory>` and `blobs/` are created with mode
`0700` (existing directories keep their permissions, so verify them), and new
SQLite files use mode `0600` (WAL mode, `synchronous=NORMAL`). Local blob
reads, listings and deletes never follow symbolic links below `storage.path`;
writes such as restore marks can follow an existing linked parent directory.

Email addresses in `sign_up_allowlist` are stored only as keyed hashes using
`identity.hash_key`. After a verified address changes,
`account_previous_email.address` stores the **complete** old address until
notification retention or account deletion removes the row (redaction applies
only to debug output during notification intake); database backups taken
during retention can contain it.

When `audit` is `true` (default `false`), `audit_event` skips Personal
namespaces. Only the metadata `codes` field holds codes without free text or
secrets; rows also retain `actor_person_id`, `actor_agent_id`,
`actor_sign_in_id`, `actor_token_id`, `actor_channel`, `target_kind`,
`target_id`, `target_key`, `target_token`, `space_id`, `tenant_id` and
timestamps until `history.audit_log` expires.

## Sealing and encryption

Blob objects are sealed with AES-256-GCM in 64 KiB frames with a random
per-object salt and location-bound authentication. Root scope keys (`account`,
`tenant`) are wrapped by `KeyProvider` (default `LocalKeyFile`); child keys
(`space`, `export`, `record`, `file`, `version`) are wrapped by their parent
scope key. Token-signing keys are wrapped under `token_signing`. Key bytes in
memory are zeroed on drop and redacted in debug output. Keep older masters in
the key file after rotating `current` so existing keys remain readable.

Personal context text is stored in `space_personal_context.text` with no
scope key row. For saved Personal context, calling
`DELETE /v1/namespaces/{namespace}/spaces/{space}/personal-context` with the
current revision returns a preview unless `confirm: true` is sent; when
confirmed, it deletes the document and its proposals immediately in the request
transaction, rotates the revision and records a `personal_context` tombstone
for cleanup of the retired revision. If only a pending proposal exists (no
saved document), `DELETE` returns `422 validation.failed` with no preview even
with `confirm: true`; decline the proposal to erase it.

## Retention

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
`ended_sessions`, `unused_devices` or `old_setup_links` deletes older rows at
the next cleanup.

## Erasure, tombstones and journal

`erase` supports both replay-only entries (empty scope list, e.g., when
account deletion starts) and scoped erasures. For a scoped erasure, it writes
a permanent tombstone (IDs, scope kind, cause `deletion`/`erasure`/`removal`
and class `hour`/`day`—never removed content) and queues `purge_rows`; for
keyed scopes (not `personal_context`), it also inserts or updates `scope_keys`
with `wrapped_key` cleared so descendants cannot be opened. `PurgeJob` runs
every `capacity.advanced.paces.purge` (`1s`) in each `work` process, deletes
cleared key rows only after their descendants are gone, and logs overdue
deletions past `history.advanced.deletion_late.first` (`30m`) or `.urgent`
(`12h`).

Appending to the S3 erasure journal is an optional post-commit step (skipped
without journal support); if an append fails after commit, `PurgeJob` retries
pending entries. After a restore, `reapply_journal` replays missing entries
and refuses a database `erasure_journal_mark` older than 41 days (or a shorter
lock minus 1 day). Startup checks blob restore marks (`<root>/marks/`)
separately.

## Account deletion

`DELETE /v1/me/account` refuses users-file accounts (`person.users_file`),
configured Server admins (`server.configured_admin`), stopped accounts and
accounts blocking a goal (`goal.owner_required`). A browser call without
`confirm` returns a `422` preview; confirming requires matching the email (or
Personal slug when no email is stored), a fresh sign-in and an
`Idempotency-Key`. A CLI call returns `202` with a browser step-up link only
when web pages are served with `web`, `step_up` and `short_links` enabled;
otherwise it returns `501 server.feature_unsupported` without issuing a link.

Immediately on commit, deletion records the deletion change and an
`auth.account_deletion` replay entry (appended post-commit when a journal is
configured), ends recovery/sign-up/email-change links, open setup links and
delete-account hand-offs, deletes password and pending email changes, moves
outside identities into `account_deletion` (deleting `account_identity`),
deletes pending profile changes and ends open browser sessions
(`account_deleted`).

The background account-change job then:

1. In each org: erases CLI sign-ins, retains agent sign-in rows marked ended
   (`account_deleted`), and removes the person (historical name stays).
2. Deletes the Personal namespace (leaving slugs taken), erases its CLI
   sign-ins and purges its agent sign-ins (post-commit journal append).
3. In the final write: deletes refresh token history, sessions, CLI sign-ins,
   devices, ends started exports, removes `account_person`,
   `account_previous_email`, `setup_link_confirm`, `setup_link`, `appearance`,
   `hand_off` and `account`, then records an `account`-scope `deletion`
   tombstone (`hour` class, post-commit journal append).
4. Calls `AccountStore::delete` for each saved outside identity, then deletes
   `account_deletion` and `account_change`.

## Org deletion and permanent records

Deleting an org clears its root `tenant` scope key, records a tombstone,
ends sign-ins, queues purge functions (`auth.tenant_rows`, `tenant.1_accounts`
and Core's tenant purges), and appends to the journal post-commit when
configured. Physical cleanup runs later in a worker and can outlast the
response. `audit_event` has no purge function in `lorebay-audit` (entries
expire with `history.audit_log`, `400d`). `operator_act` records are
permanent; no retention rule or account deletion removes them
([account-commands.md](account-commands.md)).
