# lorebay-testkit

`lorebay-testkit` provides database and object-store fixtures and shared
adapter conformance scenarios for dev-dependencies. `database::sqlite`
creates a fresh SQLite file; `database::postgres` creates a fresh database
in Postgres 18.7 (Docker required). `object_store::object_store` supplies a
fresh S3-compatible bucket in a shared SeaweedFS service;
`TestObjectStore::locked_bucket` enables Object Lock retention. The
conformance macros cover key providers, blob stores, job leases, rate
limiters, live buses, accounts, and tokens. See the rustdoc for
[`identity_fixture!`](src/fixture/identity/mod.rs),
[`conformance_account_store!`](src/conformance/account_store.rs), and
[`conformance_token_verifier!`](src/conformance/token_verifier.rs) for
fixture lifecycles, profiles, and the driver primitive contract. Shared
constants, clocks, problem assertions, fixture text, and users-file helpers
(`TEST_HASH_KEY`, `PKCE_VERIFIER`, `PKCE_CHALLENGE`, `TestClock`,
`assert_problem`, `verbatim`, `write_users_file`) live here for all Rust
suites.

## Usage

### Executable isolation suites

`TestConfig` and `RunningServer` define host-neutral configuration and account
handles, bearer kinds and a `FixtureHost` provisioning interface. A host
returns a `RunningServer` that owns its executable and identity issuer;
call `finish` after the scenario to join both. Bearers are redacted from
handle debug output.

`two_tenants` provisions Alice and Bob with separate Personal
namespaces. In org mode they also share an org; Carol remains an outsider
with her own Personal namespace. Personal-only mode gives none of these
accounts org membership.

A host expands `isolation_sweep!(start)` in its own `tests/api` suite and
supplies extra route and MCP drivers through `HostCases`. Only completed
assertions enter the executed ledger. The sweep reads `/openapi.json` and
MCP `tools/list` from the running executable; undocumented routes still
need a registration audit. Its write-operation declaration matches Core's
enum exhaustively. Library-only operations identify their owning API
suite separately from HTTP/MCP execution.

The macro caller needs `anyhow`, `tokio` and `lorebay-core`. The daemon
adapter also uses `identity_fixture!`, whose expansion needs `axum`,
`jsonwebtoken`, `aws-lc-rs`, `chrono`, `futures-util`, `lorebay-auth`,
`lorebay-http`, `lorebay-messages`, `lorebay-types`, `reqwest`, `serde_json`,
`typed-builder` and `uuid`. A runnable host with an external provider can expand
`hosted_account_store!` for just `FakeHostedStore`, without the test issuer
or provider controls. Its `provision_invitation` creates a fresh provider
identity for Auth's org invitation flow. Testkit starts no executable or
acceptance suite of its own.

Run from the repository root:

```bash
moon run libs/rust/testkit:format libs/rust/testkit:lint libs/rust/testkit:build
```

A killed test run leaves its object store container behind. Remove such
containers with:

```bash
docker rm -f $(docker ps -aq --filter label=org.lorebay.testkit=object-store)
```
