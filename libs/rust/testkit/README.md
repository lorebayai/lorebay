# lorebay-testkit

`lorebay-testkit` holds helpers for tests. `database::sqlite` gives a fresh
SQLite file and `database::postgres` a fresh database in a Postgres 18.7
container (Docker required). The test kit starts Postgres on demand and
keeps each process's container running while it has open database handles.
`object_store::object_store` gives a fresh bucket on an
S3-compatible test service, SeaweedFS, which one test run shares in a Docker
container. Crates take it as a dev-dependency only.
`TestObjectStore::locked_bucket` makes a bucket with Object Lock retention.

## Usage

Run from the repository root:

```bash
moon run libs/rust/testkit:format libs/rust/testkit:lint libs/rust/testkit:build
```

A killed test run leaves its object store container behind. Remove such
containers with:

```bash
docker rm -f $(docker ps -aq --filter label=org.lorebay.testkit=object-store)
```
