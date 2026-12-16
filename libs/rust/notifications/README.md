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

`default_notifier` returns `NoNotifier`, and the default `consumers()` and
`jobs()` helpers return empty lists. For the `mailgun` adapter, build
`MailgunNotifier` from `NotifierConfig`. Share its capabilities with
`PipelineSettings`, `DigestJob` and `RelayCopyJob`. Build `DeliveryWorker`
with the registry and `DeliverySettings`, supplying the notifier, directory,
digest sections, release predicate, web base, `UnsubscribeKeys::from_config` keys
and clock. Use the same clock and digest timer in the pipeline and digest job.
Pass the three delivery jobs explicitly to `JobRunner::start`.
The digest skips accounts undergoing deletion and covers one namespace.
Held-only relay copies are due at the end of the decision's local day.
Each copy has 24 hours to send from its original slot.

`list_inbox` lists tenant and account candidates by descending ID, with exact
space, kind key and agent filters. Stored kinds outlive their declarations.
`unread_count` takes visible spaces, with account updates and space removals;
`inbox_routes()` serves browser-session counts; `openapi()` describes them. `find_update` finds
an account's canonical code across namespaces. Check account, namespace and
update access before exposing or marking updates. Render fields in
`RenderContext` with names from `with_moment_facts`, the reader's Profile zone,
release gates, email capability, optional web base and namespace slugs.

Use `mark_read` and `mark_unread` with the account, update IDs and bus.
Account-wide updates share read state across namespaces. Read and set Digest and
Waiting on You with `notification_preferences` and
`set_notification_preference`. Both default to `On`, which clears an override.
`set_digest_setting` stores the schedule and email choice together; `digest_defaults_consumer`, `ensure_digest_settings_in` and `backfill_digest_settings` initialize `Daily` 08:00 `skip_quiet` defaults for Personal creations and existing accounts while skipping deleting or erased accounts and preserving existing settings.

Codes are account-scoped, with lowercase `up_` and 4 to 8 Crockford base32
characters. `parse_update_code` accepts surrounding whitespace and an optional
prefix and normalizes case and `o`, `i` and `l`. At the Inbox boundary require
the prefix and 4 to 8 code characters, case-insensitively, before normalization.

Register `NotificationRetentionJob` with the same bus and clock and `LibraryState` in the runner's `Parts`. It expires
updates by event time in bounded batches after 90 days and queues an Inbox
hint per affected account. It clears read state when the last generation
disappears, holds codes at least 90 more days and keeps held counts accurate. It prunes event intents after their source disappears and slot intents after expiry.
Auth's previous addresses are removed after active intake fully applies their events, excluding partial and unapplied parked events, even without email sending.
Give `retention_rules` (batch windows, assigned relay items) to `RetentionJob` and `purge_functions` to the erasure registry.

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
