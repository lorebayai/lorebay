# lorebay-audit

`lorebay-audit` lets a Host record tenant changes with `AuditConsumer`.
The Host's `AuditGate` decides whether audit was enabled when an event
occurred. `AuditConsumer` keeps one entry per eligible event in `audit_event`,
none under a deleted tenant, account, space, record or file.
`list_audit_entries` and `count_hidden_audit_entries` read filtered entries
through `AuditQuery`, newest first. `routes()` and `openapi()` serve
`GET /v1/namespaces/{namespace}/audit-events` as keyset-paginated JSON or
streamed `text/csv` exports. The crate provides a retention rule based on when
events occurred, 400 days unless `AuditRetention` says another time.

## Usage

Run from the repository root:

```bash
moon run libs/rust/audit:format libs/rust/audit:lint libs/rust/audit:build
moon run libs/rust/audit:integration
moon run libs/rust/audit:integration-postgres
moon run root:generate-entities-audit
moon run root:entities-check-audit
```

Entity tasks start disposable Postgres, apply migrations and generate or
check this crate's entities. The Postgres scenarios use Docker. A Host that
uses the crate directly enables its database backend (`sqlite` or
`postgres`) on `lorebay-core` and `lorebay-database`. Apply the Core event,
Storage, Jobs, and Audit migrations before registering the consumer.

`event_kinds()` returns `audit_log.exported` (v1) for the Host's consumer kinds
map. `consumers(entitlements, bus, kinds)` records the Host-supplied complete
event-kind map, gated by `Entitlements::audit_enabled`; `lorebay-server`
registers it and mounts `routes()` under `audit_log`. CSV export writes
`audit_log.exported` with its actor and tenant moment facts, and the audit
consumer records the entry in the same transaction when audit is on. The
transaction commits through the Host adapter before the download starts. Each
CSV batch rechecks access and membership in its own short read transaction, at
`REPEATABLE READ` on Postgres. Batches resume by keyset and include only events
through the export event's time; client waits hold no database connection.
Exported text cells starting with `=`, `+`, `-`, `@`, tab, or carriage return
get a leading `'`. A Host that uses the crate directly constructs
`AuditConsumer::new` with the Host's historical `AuditGate` and the map of
event kinds and schema versions to record, every deletion kind included.
Before accepting writes, register it with Core's `register_positions` and
pass it to `EventLog::new`, so a deletion's own write records its entry, and
run it with `LogConsumerJob`. A first registration starts at the current log
head. Include the rules returned by `lorebay_audit::retention_rules` when
calling `lorebay_jobs::jobs`.

Use `AuditConsumer::with_bus` to publish a tenant hint for each new audit
entry in the same transaction. The consumer drains after commit and republishes
hints from existing entries during recovery. Each entry holds its moment's facts
until the entry expires, by Core's `Settings::audit_kept`: give it the time
`AuditRetention` holds. Recording export events requires library version 6
or later. Drain or stop older audit holders, run workers with the complete
event-kind map, and verify the durable audit position has `handler_version >= 6`
before routing export traffic to either listener. All holders sharing a
consumer position must use the same bus configuration. For built-in adapters,
migration, and job setup, see [Live usage](../live/README.md#usage).

CSV export counts hidden entries in its pre-stream read transaction
(`REPEATABLE READ` on Postgres), capped at the export event's time, and always
sends `Lorebay-Hidden-Events` and `Lorebay-Hidden-Private-Spaces`,
including `0`.

## Invariants

- An `AuditGate` answers for the supplied event time and returns false for a
  Personal namespace. It reads rows only through the connection it is given
  and makes no outside call. Deletions and CSV exports pass their write transaction.
- Host event producers never put text or secrets in any event field,
  including `metadata`. String metadata values must be codes defined
  by the event kind. The consumer copies each string-valued metadata entry
  into the audit entry's `codes`.
