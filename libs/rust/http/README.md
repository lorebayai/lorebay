# lorebay-http

`lorebay-http` exports HTTP serving, readiness probes and Web API contracts.
Its Web API contract layer provides Hosts with list pages, `ApiJson`,
`ApiQuery`, `present`, problem responses in the request's `Accept-Language`,
route limits, listener layers, and OpenAPI filtering. `apply_body_limit` sets a
route's size; `LargeBodies` in `ProblemSettings` shares bytes above the ordinary
body limit across listeners, at most one share per account and four in all.
Caller extraction sets `BodyRoom::for_account` before reading. `filter_openapi`
selects operations by path and method, repairs local references, and drops
unreachable components. `without_exit_codes` (or `omit_exit_codes` on one
method) leaves `exit_code` out of problems for routes only the web calls. Hosts
use `idempotency_layer` to read idempotency headers and `claim_write` to record
or replay committed writes. `serve` takes a `ListenerKind` and
`ConnectionLimits`: open connections, health-only places, request-head deadlines
and `accept_retry`.
`observe_requests` takes `trusted_proxies`, logs request summaries (`WARN` past
half the request deadline), propagates and echoes `X-Request-Id` (keeping valid
UUIDs only from trusted Public proxies or Internal requests), and records HTTP
metrics; `mark_route` preserves matched templates on responses. `admit_requests`
counts until
the answer begins; `count_open_answers` until its last byte. Each refuses
`server.timeout` past the number or a client share. Reserve health-only places
only with `count_open_answers`, and merge health routes outside both layers.
The `RateLimitStore` port supports fixed windows and optional doubling waits.
The default `MemoryRateLimitStore` shares counters among clones, and
`DatabaseRateLimitStore` shares counts and waits across processes.
Both take an injected clock. `address_key` groups peers by IPv4 address or IPv6
prefix. Use disjoint key prefixes for independent limits. Keys that work with
both stores contain 1–256 Unicode code points and exclude NUL. `retention_rules`
provides the expiry rules for idempotency records and database rate-limit
windows. Postgres stores idempotency receipt times and rate-limit timestamps at
microsecond precision. `WriteOutcomeObserver` receives non-sensitive outcomes
for completed authenticated agent writes via a task-local trace off the
response path.

## Usage

Run from the repository root:

```bash
moon run libs/rust/http:format libs/rust/http:lint libs/rust/http:build \
  libs/rust/http:test libs/rust/http:integration libs/rust/http:integration-postgres
moon run root:generate-entities-http
moon run root:entities-check-http
```

Entity tasks start disposable Postgres, apply migrations and generate or
check this crate's entities.

## Configuration

See [HTTP](../../../docs/reference/server-owners/configuration.md#http) in the configuration reference
for `http.trusted_proxies` and `http.accept_language_entries`.
