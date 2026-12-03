# lorebay-storage

`lorebay-storage` holds the blob store and key provider ports, `BlobStore`
and `KeyProvider`, with their defaults, its jobs and its create migration.
Its `retention_rules` provider returns an empty list.

## Usage

Run from the repository root:

```bash
moon run libs/rust/storage:format libs/rust/storage:lint libs/rust/storage:build
```
