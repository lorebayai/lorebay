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
fixture lifecycles, profiles, and the driver primitive contract.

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
