# lorebay-storage

`lorebay-storage` holds the blob store and key provider ports, `BlobStore`
and `KeyProvider`, with their defaults, its jobs and its create migration.
The local disk store is the default, writes once by hard link and stages
under `<root>/.writes/`. Reads, listings and deletes never follow symbolic
links below `storage.path`; the configured path itself may be a link.
Reads return `NotFound` for nonregular files without waiting on them.
Deleting a linked leaf removes only that link; linked directories are skipped.
`LocalKeyFile` wraps keys in a private master-key file. `ScopeKeys` stores
key chains with zeroed-on-drop material and a root cache.
`seal`, `seal_part`, `open` and `open_range` stream location-bound AES-256-GCM
frames; aligned parts share one object header.
`S3BlobStore` keeps blobs in an S3-compatible bucket, and `write` streams
bytes into any blob store. `erase` commits permanent tombstones, erased
keys and purge obligations in a caller's write. `PurgeJob` clears those
obligations every second in each work process through `JobRunner`.
`erase` accepts replay parts alone for writes that need no tombstone.
`ErasureEntryParts::Replay` lets retries reuse a stable entry ID. For parts held
in an `Arc`, pass the underlying reference with `parts.as_ref()`.
`OrphanScan` runs at startup and then once an interval under its lease, keeping
locations named by purge rows or owners and skipping the restore mark prefix.
The restore mark job commits the next sequence in the database before
publishing it in the blob store and deleting older marks.
`retention_rules` removes done purge rows at the next retention run.
`journal_entry`, `reapply_journal` and the purge job keep the erasure
journal on a store that offers it: `reapply_journal` refuses a mark more than
41 days old, however long the store's lock is, or older than a shorter lock less
a day. The purge job logs late deletions by `DeletionLate`.
Journal listings read each name's oldest version, including across delete
markers and replacement writes.

## Usage

Run from the repository root:

```bash
moon run libs/rust/storage:format libs/rust/storage:lint libs/rust/storage:build
moon run libs/rust/storage:integration libs/rust/storage:integration-postgres
moon run root:generate-entities-storage
moon run root:entities-check-storage
```

The scenarios start an S3-compatible test service in Docker. Postgres
scenarios also need the test server described in [testkit](../testkit/README.md).

## Configuration

| Key | Default | Meaning |
| --- | --- | --- |
| `storage.blob_store` | `local` | `local` or `s3`; S3 without a bucket, or with half a static key, starts with an error logged and refuses store calls |
| `storage.path` | unset | Local blob directory; the server uses `blobs` in its data directory |
| `storage.key_file` | unset | Master-key JSON file; created 0600 on first use; unset, the provider refuses calls |
| `storage.root` | `lorebay` | Object-key root passed to `Root::new`; `ext` is reserved for the Host |
| `storage.s3.bucket` | unset | The bucket `S3BlobStore` writes; unset, every call fails with `NotConfigured` |
| `storage.s3.journal_bucket` | unset | The erasure journal's bucket, under Object Lock in compliance mode with at least 42 days of default retention. An unset bucket, absent lock configuration (`ObjectLockConfigurationNotFoundError`), wrong mode or short retention disables the journal; every other failed check request, including `NoSuchBucket`, refuses startup. Each lock check, journal page request and entry read (response body included) fails after `storage_timeout`, naming the timed-out step; startup stays unready. The key needs `s3:GetBucketObjectLockConfiguration`, `s3:PutObject`, `s3:ListBucketVersions` and `s3:GetObjectVersion` on it |
| `storage.s3.endpoint` | unset | An S3-compatible service's URL; set, requests use path-style addressing |
| `storage.s3.region` | the environment's | The bucket's region |
| `storage.s3.access_key_id` | unset | A static key's ID; set with `secret_access_key`, or neither for the environment's credential chain. Half a key starts with an error logged and refuses store calls |
| `storage.s3.secret_access_key` | unset | A static key's secret |

The server's [`capacity.advanced`](../server/README.md#configuration) keys set
`storage_timeout`, `keys.*`, `orphans.*` and the retry delays.

The key file holds version `1`, a `current` master UUIDv7 and a `masters`
array of `id`, RFC 3339 `created_at` and base64 `key` (32 bytes). Rotate by
adding a master, setting `current`, and restarting; keep earlier masters to
unwrap existing keys. The file must be regular, not a symlink, with mode no
wider than 0600. Back it up with the database and stored objects.
