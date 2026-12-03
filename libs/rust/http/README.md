# lorebay-http

`lorebay-http` exports HTTP serving, readiness probes, response envelopes,
list query data and the `RateLimitStore` port with its create migration.
Its default `MemoryRateLimitStore` counts attempts in fixed windows;
`MemoryRateLimitStore::new` takes the clock. Clones share counters.
`address_key` groups peer addresses by IPv4 or IPv6 /64. Use disjoint key
prefixes for independent limits. Its `retention_rules` provider returns
an empty list.

## Usage

Run from the repository root:

```bash
moon run libs/rust/http:format libs/rust/http:lint libs/rust/http:build
```
