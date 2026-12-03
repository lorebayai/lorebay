# lorebay-http

`lorebay-http` holds the rate limiter store port, `RateLimitStore`, with its
default and its create migration. Its `retention_rules` provider for
idempotency records and rate-limit windows returns an empty list.

## Usage

Run from the repository root:

```bash
moon run libs/rust/http:format libs/rust/http:lint libs/rust/http:build
```
