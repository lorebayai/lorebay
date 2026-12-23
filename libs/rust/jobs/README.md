# lorebay-jobs

`lorebay-jobs` runs background work for Hosts. Each `Job` declares a
`ProcessRole` (`Serve` or `Work`) and a `RunMode`. A `ClaimsRows` job
coordinates through its own row claims, and a `Leased` job runs while it
holds the lease for its fixed `LeaseKey`, a class and a key: library jobs use
`lorebay_database::LEASE_CLASS`, and a Host's jobs use the Host's own class.
The `JobLeases` port opens a `LeaseSession` with `try_take` of many keys in
one call, `free`, `heartbeat` and `close`.
`InProcessLeases` is the default, and `PostgresLeases` holds session-level
advisory locks on a dedicated connection. `JobRunner` starts jobs for the
configured roles and supervises their leases, restarts and shutdown. A job
uses `JobContext` to reach the database, bound each step and observe
shutdown and the server's assembled parts. Dropping `RunningJobs` aborts its
jobs. `every` ticks immediately and then at a positive interval until
the job stops, skipping missed ticks; `every_after` waits one interval first.
Pass retention rules and `Arc<dyn Clock>` to `jobs` to register the leased
`RetentionJob`, which deletes expired rows in batches, children first.
`load_job_cursor` reads the last committed sweep position,
and `save_job_cursor` saves progress in the same transaction as the work.
Add the crate's `migrations()` to create `job_lease` and `job_cursor`.

## Usage

Run from the repository root:

```bash
moon run libs/rust/jobs:format libs/rust/jobs:lint libs/rust/jobs:build
moon run libs/rust/jobs:integration
moon run libs/rust/jobs:integration-postgres
moon run root:generate-entities-jobs
moon run root:entities-check-jobs
```

Entity tasks start disposable Postgres, apply migrations and generate or
check this crate's entities. The Postgres scenarios use Docker.

## Configuration

| Key | Default | Values |
| --- | --- | --- |
| `jobs.leases` | `in_process` | `in_process` holds leases within one process. `postgres` uses advisory locks shared by every participating process on the same database. |

Hosts construct `InProcessLeases::default()` for the in-process adapter and
share it across runners in the same process. For `postgres`, the Host passes
its Postgres database URL to `PostgresLeases::new`. Opening a `PostgresLeases`
session requires the `postgres` Cargo feature of `lorebay-database`.
