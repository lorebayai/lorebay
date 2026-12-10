# lorebay-testkit

`lorebay-testkit` holds helpers for tests. `database::sqlite` gives a fresh
SQLite file and `database::postgres` a fresh database in a Postgres 18.7
container (Docker required). The test kit starts Postgres on demand and
keeps each process's container running while it has open database handles.
`object_store::object_store` gives a fresh bucket on an
S3-compatible test service, SeaweedFS, which one test run shares in a Docker
container. Crates take it as a dev-dependency only.
`TestObjectStore::locked_bucket` makes a bucket with Object Lock retention.
`conformance_key_provider!`, `conformance_blob_store!`,
`conformance_job_leases!`, `conformance_rate_limiter!` and
`conformance_live_bus!` expand, in a test target, to the scenarios every
adapter of that port passes, given the name of an async function that builds
the adapter; the job leases, rate limiter and live bus sets take two
processes' adapters.

`identity_fixture!()` defines a test module with `FakeIssuer`,
`TestSigningKey`, `FakeHostedStore`, `SessionToken` and a server guard.
The issuer serves real HTTP JWKS and credentials. Bind the hosted store to
`AccountInbound` before returning it, and call the guard's `finish` after the
scenario to stop and join its HTTP server.

`conformance_account_store!(factory, Driver)` selects password-only accounts;
add `hosted` for inbound operations and setup links.
`conformance_token_verifier!(factory, Driver)` selects local tokens; add
`oidc` for JWKS rotation and fetch failures. Each factory runs an async
callback borrowing its driver, with a fresh database and backend guards for
that callback's lifetime. Expand the fixture before declaring factories.
The [auth factories](../auth/tests/api/conformance.rs) and their
[driver](../auth/tests/api/conformance/driver.rs) show the required public API,
clock, committed-record and event observations, including request device
headers. These macros expand in the consuming crate; testkit adds no auth
or Core dependency.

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
