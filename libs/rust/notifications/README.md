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
through `LogConsumerJob`. Its settings take the `RecipientDirectory`, `LiveBus`, release predicate and
Host handler version (`ServerBuilder::notification_handler_version`). The first
instance starts at the log head, a rebuild at the oldest retained event. Account events target their
account. The directory resolves recipients, Personal namespaces and kept facts.
Released Inbox types with fields write updates and account hints together.

`EmailsConfig::check` turns `emails` into `EmailSettings`. `default_notifier`
builds `MailgunNotifier` when `notifier.adapter` is `"mailgun"` (falling back to
`NoNotifier` if its HTTP client fails to build) and `NoNotifier` for `"none"`.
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
`RenderContext` with `with_moment_facts`, zone, gates, email, web base and slugs.

Use `mark_read` and `mark_unread` with account, update IDs and bus. Read and set
Digest and Waiting on You with `notification_preferences` and
`set_notification_preference` (`On` clears overrides). `set_digest_setting`,
`digest_defaults_consumer`, `ensure_digest_settings_in` and
`backfill_digest_settings` manage schedules and initialize `Daily` `skip_quiet`
defaults for active accounts. Codes use lowercase `up_` + 4–8 Crockford base32
characters (`parse_update_code` normalizes whitespace, optional prefix, case and
`o`/`i`/`l`).

`NotificationRetentionJob` expires 90-day updates, clears read state, holds
codes 90+ days, prunes old intents, removes auth's previous addresses after active
intake, and registers `retention_rules` and `purge_functions` with storage.

Run the checks from the repository root; Postgres integration needs Docker. The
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

| Config key | Meaning |
| --- | --- |
| `notifier.adapter` | `none` (default) or `mailgun` |
| `notifier.{security,transactional,activity}_from`, `_key` | Each class's sender address, which the notifier returns as the full `Lorebay <address>` From value, and the Mailgun sending key for its domain (`Secret`). |
| `notifier.mailgun_api_url` | Mailgun API base URL, default `https://api.mailgun.net`. |
| `notifications.unsubscribe_keys` | Signing keys by ID (0 to 255), each base64url of at least 32 bytes. The highest ID signs new links and all listed keys verify links during rotation. |
| `emails.send_at_once`, `emails.single_emails_per_hour`, `emails.keep_trying_for` | `16` (1 to 500) emails one work process sends at once; `5` (1 to 100) of one agent's asks emailed singly to a person in an hour before a summary; `24h` (`1m` to `30d`) of trying to send. Digests, summaries and relay copies stop at 7 days, and a very short time can give up a digest before it is sent. |
| `emails.advanced.digest_every`, `.digest_hour`, `.digest_lines`, `.quote.text`, `.quote.line`, `.codes.tries`, `.codes.crowding` | `24h` (`1s` to `24h`, `24h` follows the reader's calendar); `8` (0 to 23), a new account's digest hour; `5` (1 to 50) requests and updates listed before the rest are counted; `300` (200 to 2,000) quoted characters in a body; `80` (20 to 200) in a subject or preview, and in the Inbox's request headline; update codes grow longer after `8` (2 to 50) taken draws, or past one in `1024` (16 to 65,536) used. |
| `emails.advanced.provider.timeout`, `.provider.reply`, `.retry.first`, `.retry.longest`, `.retry.jitter` | `10s` (`1s` to `60s`) a send; `8KiB` (`1KiB` to `1MiB`) of reply read; waits from `30s` doubling to a twenty-fourth of `keep_trying_for` (`longest` is below it, `first` at most `longest`), varied by `20` (0 to 100) percent. |

Mailgun logs an error and leaves a class Inbox-only if its address or key
is missing. Email requires a valid API URL and at least one usable sender.

## Invariants

- Event producers validate fields and metadata against their event kind.
  Supply only the kind's IDs, versions, enumerated values, numbers and
  recorded keys. The type handler supplies Core's notification text at
  render time.
- Raise the library or Host handler version (`notification_handler_version`)
  whenever a type is added or a change affects what the consumer writes.
