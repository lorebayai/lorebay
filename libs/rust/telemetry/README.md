# lorebay-telemetry

`lorebay-telemetry` is the crate for a server's logging and OpenTelemetry
export. It exports nothing yet.

## Usage

Run from the repository root:

```bash
moon run libs/rust/telemetry:format libs/rust/telemetry:lint libs/rust/telemetry:build
```

## Invariants

Only a service's `main` calls `init`, once per process. It holds the
telemetry guard until the process exits. Test start helpers never call
`init`.
