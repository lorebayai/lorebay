# Storage

- **Status:** Proposed
- **Level:** System
- **Parent:** [System architecture](system.md)
- **Related:** [Data model](data-model.md),
  [Library storage](../../lib/docs/architecture/storage.md)

> SQLite and Postgres are available for the database. Files use a local
> directory; the S3 backend below is proposed.
>
> Storage backends are chosen at deployment and never change afterward.

## 1. Purpose

A default deployment must run with no external services, while a team that
wants its data on external services can use S3 for files and Postgres for
the database. The library's data layer and file storage interface, in
[Library storage](../../lib/docs/architecture/storage.md), keep the rest of
`lorebayd` the same for all of them.

## 2. Scope

This doc covers the backends Lorebay runs, its data directory and its
backups. The rules every file and every transaction follow are in
[Library storage](../../lib/docs/architecture/storage.md); Lorebay's tables
are in [Data model](data-model.md).

It does not cover:

- moving an existing deployment between backends, such as from a local
  directory to S3, or from SQLite to Postgres;
- storage services other than Amazon S3 that offer the S3 API, such as
  MinIO: the S3 backend relies on Amazon S3's conditional writes.

## 3. Layers

| Layer | Default backend | Other backend |
| --- | --- | --- |
| Database | SQLite | Postgres |
| File storage | Local directory | S3 |

- **No external dependencies by default.** `lorebayd` starts with a data
  directory that holds the SQLite file and the file content.
- **A data directory or Postgres database written by an earlier release is
  refused at startup.** Replace it with an empty one; the users file
  recreates the accounts. There is no in-place upgrade until the fixed
  daily-use deployment exists. Database compatibility is checked before
  reading the users file, so an invalid or missing users file does not hide
  the earlier-release refusal. A fresh database may be initialized before
  users-file validation refuses startup.
- **`database_url` chooses Postgres; leaving it unset chooses SQLite.** Set
  `LOREBAYD__DATABASE_URL` or the JSON key to a `postgres://` or
  `postgresql://` connection URL. SQLite uses `lorebay.sqlite3` in the data
  directory. With either database, the data directory holds local file
  content and signing keys; preserve it across restarts.
- **One database holds the library's tables and Lorebay's.** `lorebayd`
  holds one connection pool, limited to one connection on SQLite. It turns
  on the library's backend that matches its database, and hands the library
  the transactions it opens. At startup it acquires SQLite's immediate
  write lock or Postgres's transaction-scoped advisory lock, then calls the
  composed product migrator inside that transaction: the library group
  first and Lorebay's second, each with its own history. A failure in either
  group rolls back both schemas and histories. The product alone commits.
- **Entities come from Postgres.** Both backends use the same generated files.
  CI regenerates and checks the diff.
- **A deployment runs on one host.** Every backend assumes a single
  `lorebayd` process.
- **Backups of the data directory need the service stopped.** Copy it only
  while `lorebayd` is stopped; a copy taken while it runs may hold a corrupt
  SQLite file.
  With Postgres, back up the database and data directory while the server
  is stopped so records, files and signing keys belong to the same snapshot.

## 4. File storage

- **With a local directory**, `lorebayd` issues short-lived URLs and serves
  the files itself. It receives an upload into a temporary file in the data
  directory and flushes it to disk. It then hard-links the file into place,
  which fails if a file is already there, and removes the temporary file. It
  rejects an upload without the header the upload URL came with, and an
  upload over the size limit. An interrupted upload leaves only the
  temporary file. A background job removes old temporary uploads and old
  stored content in regular files with names outside the library's location format.
  It rechecks file type and modification time before deleting. See
  [System architecture](system.md#6-background-jobs).
- **Local listing resumes Linux directory seek cookies** through
  [Rustix](https://docs.rs/rustix/1.1.6/rustix/fs/struct.RawDirEntry.html#method.next_entry_cookie).
  Its cursor records the directory's device and inode; a replaced directory
  starts a new walk. Each page consumes at most the requested limit in
  directory entries and stats only valid locations in that page, so a scan
  is linear. After four seconds of page work it returns the processed prefix
  and its cookie, leaving time for reference checks and a checkpoint within
  the cleanup budget.
- **Every download is checked against its record.** The file URLs
  `lorebayd` serves ask the library whether the file is still recorded,
  so a URL stops working once its file is deleted.
- **With S3**, `lorebayd` issues presigned URLs, and file content never passes
  through `lorebayd`. It signs `If-None-Match: *` into each upload URL. S3
  rejects an upload that leaves the header out, and refuses to write over an
  existing object.
- **A file must not exceed 5 GB**, the limit of a single S3 upload, and
  the most the size limit can be set to.
- **PNG, JPEG, GIF and WebP images and PDFs open in the browser.** Lorebay
  gives the library this fixed list, under the library's
  [inline rule](../../lib/docs/architecture/storage.md#3-file-storage). No
  setting changes it.

## 5. References

- [Amazon S3: preventing object overwrites with conditional writes](https://docs.aws.amazon.com/AmazonS3/latest/userguide/conditional-writes.html):
  an upload with `If-None-Match: *` fails with 412 when the key already
  exists, and must be signed with Signature Version 4.
