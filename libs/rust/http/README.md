# lorebay-http

`lorebay-http` exports HTTP serving, readiness probes, `Envelope` responses
and `ListQuery` data. Its Web API contract layer provides Hosts with list
pages, problem responses, route limits, listener layers, and full and public
OpenAPI documents.

The `RateLimitStore` port has a create migration. Its default
`MemoryRateLimitStore` counts attempts in fixed windows;
`MemoryRateLimitStore::new` takes the clock. Clones share counters.
`address_key` groups peer addresses by IPv4 or IPv6 /64. Use disjoint key
prefixes for independent limits. Its `retention_rules` provider for
idempotency records and rate-limit windows returns an empty list.

## Usage

Run from the repository root:

```bash
moon run libs/rust/http:format libs/rust/http:lint libs/rust/http:build libs/rust/http:integration
```

## Configuration

| Key | Default | Description |
| --- | --- | --- |
| `http.trusted_proxies` | None | A list or comma-separated value of IP addresses and CIDR networks. By default, no forwarded hop names the client. |
