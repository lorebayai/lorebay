# lorebay-telemetry

`lorebay-telemetry` is the crate for a server's logging and OpenTelemetry
export. `init` writes JSON or text logs to stdout and exports spans and
metrics over OTLP/HTTP when a collector endpoint is configured.

## Usage

Run from the repository root:

```bash
moon run libs/rust/telemetry:format libs/rust/telemetry:lint libs/rust/telemetry:build libs/rust/telemetry:integration
```

## Configuration

See [Telemetry](../../../docs/reference/server-owners/configuration.md#telemetry) in the configuration
reference for `telemetry.*` keys, defaults and ranges.

## Invariants

Only a service's `main` calls `init`, once per process, and holds the guard
until the process exits. Test start helpers never initialize telemetry. Log
selected safe fields only; never log a whole configuration, request, token or
password. A new metric attribute key joins `METRIC_ATTRIBUTE_KEYS` only when its
values are a fixed, code-defined set; otherwise export drops it.

## Docs

See [Monitoring and operations][ops] for the metric catalog, log-level contract
and golden-signals alerts.

[ops]: ../../../docs/server/keep-running/health-and-errors.md#opentelemetry
