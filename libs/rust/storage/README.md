# lorebay-storage

`lorebay-storage` holds the blob store and key provider ports, `BlobStore`
and `KeyProvider`, with their defaults, its jobs and its create migration.
`LocalKeyFile` wraps keys in a private master-key file. `ScopeKeys` stores
key chains with zeroed-on-drop material and a five-minute root cache.
`seal`, `open` and `open_range` stream location-bound AES-256-GCM frames.
`S3BlobStore` keeps blobs in an S3-compatible bucket, and `write` streams
bytes into any blob store. `erase` commits permanent tombstones, erased
keys and purge obligations in a caller's write. `PurgeJob` clears those
obligations every second in each work process. `OrphanScan` runs at startup
and daily under its lease, keeping locations named by purge rows or owners. `retention_rules` removes done purge rows
at the next retention run.

## Usage

Run from the repository root:

```bash
moon run libs/rust/storage:format libs/rust/storage:lint libs/rust/storage:build
moon run libs/rust/storage:integration libs/rust/storage:integration-postgres
```

The scenarios start an S3-compatible test service in Docker. Postgres
scenarios also need the test server described in [testkit](../testkit/README.md).

Register `purge_functions()` and each location owner with `ErasureRegistry`.
Compose handlers for the same scope kind and cause into one function; the
registry refuses duplicate pairs. Before writing an object, call
`record_bytes`; a save calls `lock_scope_for_publish` and `take_bytes` in
its transaction. Row readers and writers check `covering_tombstones` for
all their scopes, including a person's account. Run both jobs through `JobRunner` in the Work role, using
`JobContext` for the database. Both jobs take the same `Clock` as the key store.

## Configuration

| Key | Default | Meaning |
| --- | --- | --- |
| `storage.key_file` | unset | Master-key JSON file; created 0600 on first use; unset, the provider refuses calls |
| `storage.root` | `lorebay` | Object-key root passed to `Root::new`; `ext` is reserved for the Host |
| `storage.s3.bucket` | unset | The bucket `S3BlobStore` writes; unset, every call fails with `NotConfigured` |
| `storage.s3.journal_bucket` | unset | The bucket of the erasure journal |
| `storage.s3.endpoint` | unset | An S3-compatible service's URL; set, requests use path-style addressing |
| `storage.s3.region` | the environment's | The bucket's region |
| `storage.s3.access_key_id` | unset | A static key's ID; set with `secret_access_key`, or neither for the environment's credential chain |
| `storage.s3.secret_access_key` | unset | A static key's secret |

The key file holds version `1`, a `current` master UUIDv7 and a `masters`
array of `id`, RFC 3339 `created_at` and base64 `key` (32 bytes). Rotate by
adding a master, setting `current`, and restarting; keep earlier masters to
unwrap existing keys. The file must be regular, not a symlink, with mode no
wider than 0600. Back it up with the database and stored objects.
