# lorebay-notifications

`lorebay-notifications` turns recorded events into Inbox updates and email. It gives
Hosts Core's notices for security, tenancy, spaces, tasks, Knowledge, agents, tokens
and requests, a checked registry for Host types, and jobs for delivery and retention.

## Usage

Build a `TypeRegistry` from `core_types()` followed by Host declarations.
Each `NotificationType` declares its key, class, optional Inbox kind,
email rule, event kinds and versions, optional release surface and handler.
The registry preserves declaration order and checks keys, rules and
overlapping event claims. Core defines ten Inbox kinds. A `HostKind` has a
prefixed key, a consistent label and one of five Inbox filter groups.

For each `notification_instances` entry, build a `NotificationConsumer` with
`for_instance` and the registry, register it with Core's event log and run it
through `LogConsumerJob`. Its settings take the `RecipientDirectory`, `LiveBus`,
release predicate and Host handler version. The first instance starts at the log
head, a rebuild at the oldest retained event. Account events target their
account. The directory resolves recipients, Personal namespaces and kept facts.
Released Inbox types with fields write updates and account hints together.

`default_notifier` builds `MailgunNotifier` when `notifier.adapter` is
`"mailgun"` (falling back to `NoNotifier` if its HTTP client fails to build) and
`NoNotifier` for `"none"`. `consumers(registry, settings, instances)` builds one
`NotificationConsumer` per active or building generation instance, and
`jobs(registry, settings, bus, digest_timer)` registers `DeliveryWorker`,
`RelayCopyJob`, `DigestJob` and `NotificationRetentionJob`, sharing
`Notifier::capabilities()`, `RecipientDirectory`, `UnsubscribeKeys::from_config`,
the clock and release gates.
The digest skips accounts being deleted, covers one namespace and links through
`RecipientDirectory::space_paths`. It takes what waits on the reader from
`DigestSections`, neither lists nor counts an update already mailed on its own,
and names tasks by title. A `Notifier` sends `inline_images` inline.
Held-only relay copies are due when the decision's day ends, with 24 h to send.

`list_inbox` and `unread_count` serve library-level queries; `routes()` serves `GET
/namespaces/{namespace}/inbox` (keyset paging by ID in `newest`/`oldest`, `after`
code or `position`, filters, omitting `read` for non-browser callers, `new_work`
for New for you, the only items with `record_title`) and `GET
/namespaces/{namespace}/inbox/{update}` (with live, removed or key-only record
facts; leaves unread), `inbox_routes()` serves browser-only `counts` and `POST
/namespaces/{namespace}/inbox/mark-read` (`inbox_scope_in`, `{update, read}`,
`{task}` or `{through}`, idempotent, bumps `display_revision`), `settings_routes()` serves
`GET`/`PATCH /me/notification-settings` (`501` without email, `422
notifications.unsubscribe_token_invalid` when unaccepted), and `openapi()`
describes all six operations. `state(parts)` reads Config, `DigestTimer`,
`LiveBus`, `RecipientDirectory` and `Bases`. `find_update` finds canonical codes
across namespaces; check access before exposing updates. Render in
`RenderContext` with `with_moment_facts`, zone, gates, email, web base and slugs.

Use `mark_read` and `mark_unread` with account, update IDs and bus. Read and
set Digest and Waiting on You with `notification_preferences` and
`set_notification_preference` (`On` clears overrides). `set_digest_setting`,
`digest_defaults_consumer`, `ensure_digest_settings_in` and `backfill_digest_settings`
manage schedules and initialize `Daily` 08:00 `skip_quiet` defaults for active accounts.

Codes use lowercase `up_` + 4–8 Crockford base32 characters (`parse_update_code`
normalizes whitespace, optional prefix, case and `o`/`i`/`l`).

`NotificationRetentionJob` expires 90-day updates, clears read state, holds
codes 90+ days, prunes old intents, removes auth's previous addresses after active
intake, and registers `retention_rules` and `purge_functions` with storage.

Run the checks from the repository root. Postgres integration needs Docker.

```bash
moon run libs/rust/notifications:format libs/rust/notifications:lint libs/rust/notifications:build
moon run libs/rust/notifications:test
moon run libs/rust/notifications:integration
moon run libs/rust/notifications:integration-postgres
```

Regenerate and check `entity-tables.txt`'s entities from the root after schema
edits. The generator applies the ordered OSS migrations to disposable Postgres.

```bash
moon run root:generate-entities-notifications
moon run root:entities-check-notifications
```

## Configuration

| Config key | Meaning |
| --- | --- |
| `notifier.adapter` | `none` (default) or `mailgun` |
| `notifier.{security,transactional,activity}_from` | The sender address for each class. The notifier returns the full `Lorebay <address>` From value. |
| `notifier.{security,transactional,activity}_key` | The Mailgun sending key for each class's domain (`Secret`). |
| `notifier.mailgun_api_url` | Mailgun API base URL, default `https://api.mailgun.net`. |
| `notifications.unsubscribe_keys` | Signing keys by ID (0 to 255), each base64url of at least 32 bytes. The highest ID signs new links and all listed keys verify links during rotation. |

Mailgun logs an error and leaves a class Inbox-only if its address or key
is missing. Email requires a valid API URL and at least one usable sender.

## Invariants

- Event producers validate fields and metadata against their event kind.
  Supply only the kind's IDs, versions, enumerated values, numbers and
  recorded keys. The type handler supplies Core's notification text at
  render time.
- Raise the corresponding library or Host handler version whenever a type
  is added or a change affects what the consumer writes.
