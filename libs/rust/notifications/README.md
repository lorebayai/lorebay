# lorebay-notifications

`lorebay-notifications` turns events into Inbox updates and email. It provides
Core notices for security, tenancy, spaces, goals, tasks, Knowledge, agents,
tokens and requests, a Host type registry, and delivery and retention jobs.

## Usage

Build a `TypeRegistry` from `core_types()` followed by Host declarations.
Each `NotificationType` declares its key, class, optional Inbox kind,
email rule, event kinds and versions, optional release surface and handler.
The registry preserves declaration order and checks keys, rules and
overlapping event claims. Core defines ten Inbox kinds. A `HostKind` has a
prefixed key, a consistent label and one of five Inbox filter groups.

For each `notification_instances` entry, build a `NotificationConsumer` with
`for_instance` and the registry, register it with Core's event log and run it
through `LogConsumerJob`. Its settings take the `RecipientDirectory`, `LiveBus`, release predicate and
Host handler version (`ServerBuilder::notification_handler_version`). The first
instance starts at the log head, a rebuild at the oldest retained event. Account events target their
account. The directory resolves recipients, Personal namespaces and kept facts.
Released Inbox types with fields write updates and account hints together.

`EmailsConfig::check` turns `emails` into `EmailSettings`. `default_notifier`
builds `MailgunNotifier` for `"mailgun"` or `SmtpNotifier` for `"smtp"`, falling
back to `NoNotifier` on a client build error, and `NoNotifier` for `"none"`.
`consumers(registry, settings, instances)` builds one `NotificationConsumer` per
active or building generation instance, and `jobs(registry, settings, bus)`
registers `DeliveryWorker`, `RelayCopyJob`, `DigestJob` and
`NotificationRetentionJob`, sharing the directory, settings,
`Notifier::capabilities()`, `UnsubscribeKeys::from_config`, the clock and
release gates. The digest skips accounts being deleted, covers one namespace,
leaves out mailed updates and results under review, and links through
`RecipientDirectory::space_paths`. A `Notifier` sends `inline_images` inline.
Held-only relay copies are due as the decision's day ends.

`list_inbox` and `unread_count` serve library-level queries; `routes()` serves `GET
/namespaces/{namespace}/inbox` (keyset paging by ID in `newest`/`oldest`, `after`
code or `position`, filters, omitting `read` for non-browser callers, `new_work`
for New for you, `record_title` on every item about a task) and `GET
/namespaces/{namespace}/inbox/{update}` (with live, removed or key-only record
facts; leaves unread), `inbox_routes()` serves browser-only `counts` and `POST
/namespaces/{namespace}/inbox/mark-read` (`inbox_scope_in`, `{update, read}`,
`{task}` or `{through}`, idempotent, bumps `display_revision`), `settings_routes()` serves
`GET`/`PATCH /me/notification-settings` (`501` without email, `422
notifications.unsubscribe_token_invalid` when unaccepted), and `openapi()`
describes all six operations. `state(parts)` reads Config, `EmailSettings`,
`LiveBus`, `RecipientDirectory` and `Bases`. `find_update` finds canonical codes
across namespaces; check access before exposing updates. Render in
`RenderContext` with `with_moment_facts`, zone, gates, email and web base.

Use `mark_read` and `mark_unread` with account, update IDs and bus. Read and set
Digest and Waiting on You with `notification_preferences` and
`set_notification_preference` (`On` clears overrides). `set_digest_setting`,
`digest_defaults_consumer`, `ensure_digest_settings_in` and
`backfill_digest_settings` manage schedules and initialize `Daily` `skip_quiet`
defaults for active accounts. Codes use lowercase `up_` + 4–8 Crockford base32
characters (`parse_update_code` normalizes whitespace, optional prefix, case and
`o`/`i`/`l`).

`NotificationRetentionJob` expires updates, holds codes and prunes old intents
by `NotificationHistory`, clears read state, removes auth's previous addresses
after active intake, and registers `retention_rules` and `purge_functions`.

Run checks from the repository root; Mailpit and Postgres need Docker. The
last two commands regenerate and check `entity-tables.txt`'s entities after
schema edits, applying the ordered OSS migrations to disposable Postgres.

```bash
moon run libs/rust/notifications:format libs/rust/notifications:lint libs/rust/notifications:build
moon run libs/rust/notifications:test
moon run libs/rust/notifications:integration
moon run libs/rust/notifications:integration-postgres
moon run root:generate-entities-notifications
moon run root:entities-check-notifications
```

## Configuration

See [Email](../../../docs/reference/server-owners/configuration.md#email) for `notifier.*` and
`notifications.unsubscribe_keys`, and
[Emails](../../../docs/reference/server-owners/configuration.md#emails) and
[Everyday settings](../../../docs/reference/server-owners/configuration.md#everyday-settings) for
`emails.*`.

Both adapters log missing or invalid key names and disable the affected class.
Mailgun requires its class keys; SMTP uses one credential pair for all classes.

## Invariants

- Event producers validate fields and metadata against their event kind.
  Supply only the kind's IDs, versions, enumerated values, numbers and
  recorded keys. The type handler supplies Core's notification text at
  render time.
- Add a `NOTIFICATIONS_HANDLER_CHANGES` line for each new type or write change;
  never remove one. Hosts raise `notification_handler_version` instead.
