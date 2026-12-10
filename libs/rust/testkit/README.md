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

`identity_fixture!()` defines the public test types `FakeIssuer`,
`TestSigningKey`, `FakeHostedStore`, and a server guard in the calling crate.
The issuer serves JWKS and credentials over real HTTP. Bind the hosted
store to `AccountInbound` before returning it, then call the guard's
`finish` after the scenario to stop and join the HTTP server.

`conformance_account_store!(factory, Driver)` selects read-only password
accounts; add `hosted` for inbound operations and setup links.
`conformance_token_verifier!(factory, Driver)` selects local tokens; add
`oidc` for JWKS rotation, retention boundaries, and fetch failures. Each
factory runs an async callback borrowing its driver in a fresh database
environment and keeps the database and server alive for that callback.
Callers implement environment primitives and invoke the macro; the macros
own contract assertions, request contents, and subscenarios.

The driver uses these public types; async operations return `anyhow::Result`:

| Primitive | Return type or contract |
| --- | --- |
| `state()`, `account_store()` | `&AuthState`, `Arc<dyn AccountStore>` |
| Async `dispatch(Request<Body>)` | `Result<Response>`; dispatches through real auth routes |
| `set_time(SystemTime)` | Sets the time returned by `state().clock` |
| `take_events()` | `Vec<Event>`; drains the scenario's observed events |
| `take_records()`, `snapshot_records()` | `Vec<Vec<OperationWriteRecord>>`; drains or copies commits |
| Async `create_org(Uuid, &str)`, `personal_tenant(&str)` | `Result<Tenant>` |
| Async `people_in(&str)` | `Result<Vec<Person>>`; reads through Core's public API |
| `sign_local(&Secret<String>, &Value)` | `Result<Secret<String>>`; preserves the original token's header |
| `sign_outside(&Value)` | `Result<Secret<String>>`; signs with the initial issuer key |
| `issuer()`, `new_signing_key(&str)` | `Result<&FakeIssuer>`, `Result<TestSigningKey>` |
| Async `provider_request(&str, Value)` | `Result<Value>`; calls the credentials HTTP endpoint |
| Async `issue(&Value)` | `Result<Secret<String>>`; uses the issuer's real token issuance endpoint |
| Async `credentials(&str)` | `Result<(Secret<String>, Secret<String>)>`; CLI and agent tokens |

Local profiles do not call hosted primitives. The fixture and macros expand
in the consuming crate, so testkit depends on neither auth nor Core. The
macro doc comments also list this interface; callers need no access to a
crate's private harness and do not reimplement assertions.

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
