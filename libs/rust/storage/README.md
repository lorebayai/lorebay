# lorebay-storage

`lorebay-storage` holds the blob store and key provider ports, `BlobStore`
and `KeyProvider`, with their defaults, its jobs and its create migration.
`S3BlobStore` keeps blobs in an S3-compatible bucket, and `write` streams
bytes into any blob store. Its `retention_rules` provider returns an empty
list.

## Usage

Run from the repository root:

```bash
moon run libs/rust/storage:format libs/rust/storage:lint libs/rust/storage:build
moon run libs/rust/storage:integration libs/rust/storage:integration-postgres
```

The scenarios start an S3-compatible test service in Docker.

## Configuration

| Key | Default | Meaning |
| --- | --- | --- |
| `storage.s3.bucket` | unset | The bucket `S3BlobStore` writes; unset, every call fails with `NotConfigured` |
| `storage.s3.journal_bucket` | unset | The bucket of the erasure journal |
| `storage.s3.endpoint` | unset | An S3-compatible service's URL; set, requests use path-style addressing |
| `storage.s3.region` | the environment's | The bucket's region |
| `storage.s3.access_key_id` | unset | A static key's ID; set with `secret_access_key`, or neither for the environment's credential chain |
| `storage.s3.secret_access_key` | unset | A static key's secret |
