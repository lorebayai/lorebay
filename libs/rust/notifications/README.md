# lorebay-notifications

`lorebay-notifications` lets a Host turn recorded events into account and
tenant Inbox updates with stable codes, read state and account-wide email
preferences. It provides Core's account security and tenancy notices, a
checked registry for Host types, and the jobs that project and retain
updates.

## Usage

Start with `core_types()` and append Host declarations before building a
`TypeRegistry`. A `NotificationType` declares a stable key, class, optional
Inbox kind, email rule, event kinds and schema versions, optional release
surface, and a handler that extracts fields and renders them. The registry
keeps declaration order and rejects malformed or duplicate type keys,
reserved type prefixes, invalid class and email combinations, and
overlapping claims on an event kind and schema version. Core defines ten
Inbox kinds. A `HostKind` gives a Host's kind a prefixed key, a label, and one
of the five Inbox filter groups. The registry checks the key and requires
consistent labels and groups wherever that key is used.

Configure `NotificationConsumer` with the registry and `PipelineSettings`,
supplying a `RecipientDirectory`, Core `LiveBus`, release predicate, and
Host handler version. Register the consumer with Core's event log and run
its log handler through `LogConsumerJob`. A new registration starts at the
log head. An account event targets its account. For tenant events, the
directory resolves the recorded people to accounts and supplies Personal
namespaces when the type files there. For example, removal from an org
reaches the recipient's Personal Inbox. The consumer writes updates for
released Inbox types when their handler returns fields. It queues
account-scoped Inbox hints in the update transaction and drains them after
commit.
Publication recovery reconstructs account scopes from committed updates.

Use `list_inbox` to page through active candidates for an account in a tenant,
including the account-wide rows. It takes a descending ID cursor and
optional exact space, raw kind key, and agent filters. `unread_count` counts
all unread tenant and account-wide candidates for the selected account and
tenant. `find_update` takes an account and a canonical code and can return
a candidate from any of that account's namespaces. A stored kind key remains
readable after its declaration is removed. Check the caller's account,
namespace and update access before exposing candidates or counts and
applying marks. To render a candidate, pass its type key and fields to the
registry with the current names and reader's profile time zone in
`RenderContext`. Supply the Host's release gates, email capability, and
web base if it has one.

Use `mark_read` and `mark_unread` with the account, selected update IDs and
bus. An account-wide update shares its read state across namespaces. Use
`notification_preferences` and `set_notification_preference` to read or
set the account's Digest and Waiting on You email choices. Both default to
`On`, and setting a choice to `On` clears its override.

Codes are account-scoped and use lowercase `up_` with 4 to 8 Crockford
base32 characters. `parse_update_code` normalizes case and the aliases
`o`, `i` and `l`, and accepts surrounding whitespace and an optional
prefix. At the Inbox operation boundary, require the `up_` prefix and
4 to 8 code characters, case-insensitively, before normalization.

Register `NotificationRetentionJob` with the same bus and a clock. It
expires updates by event time in bounded batches after 90 days and queues
an Inbox hint for each affected account. When the last generation of an
update disappears, the job clears its read state and keeps its code
reserved for at least 90 more days. The job maintains each account's
held-code count as it releases expired reservations.

Run the development checks from the repository root. The Postgres
integration task needs Docker.

```bash
moon run libs/rust/notifications:format libs/rust/notifications:lint libs/rust/notifications:build
moon run libs/rust/notifications:test
moon run libs/rust/notifications:integration
moon run libs/rust/notifications:integration-postgres
```

The shared entity generator applies the ordered OSS migration set,
including `create_notifications`, to disposable Postgres. It generates
only the tables in `entity-tables.txt`. From the repository root, regenerate
after a schema edit and check the committed entities with these tasks.

```bash
moon run libs/rust/notifications:generate-entities
moon run libs/rust/notifications:entities-check
```

## Invariants

- Event producers validate fields and metadata against their event kind.
  Supply only the kind's IDs, versions, enumerated values, numbers and
  recorded keys. The type handler supplies Core's notification text at
  render time.
- Raise the corresponding library or Host handler version whenever a type
  is added or a change affects what the consumer writes.
