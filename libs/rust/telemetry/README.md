# lorebay-telemetry

`lorebay-telemetry` is the crate for a server's logging and OpenTelemetry
export. `init` writes JSON or text logs to stdout and exports spans and
metrics over OTLP/HTTP when a collector endpoint is configured.
`init_logging` writes JSON logs to stderr using `LoggingConfig`.

## Usage

Run from the repository root:

```bash
moon run libs/rust/telemetry:format libs/rust/telemetry:lint libs/rust/telemetry:build libs/rust/telemetry:integration
```

`init_logging(&LoggingConfig)` reads no environment variables.

## Configuration

| Key | Default | Description |
| --- | --- | --- |
| `telemetry.log_filter` | `info` | Tracing filter directives for logs and exported spans. |
| `telemetry.log_format` | `json` | Use `json` or `text` for stdout logs. |
| `telemetry.otlp_endpoint` | None | Collector base URL. Export is disabled when absent. |
| `telemetry.export_interval_ms` | `10000` | Interval between exports in milliseconds. |
| `LoggingConfig.level` | `info` | Log level for `init_logging`: `off`, `error`, `warn`, `info`, `debug` or `trace`. |

## Invariants

Only a service's `main` calls `init` or `init_logging`, once per process.
When using `init`, it holds the telemetry guard until the process exits.
Test start helpers never call either initializer. Log selected safe fields
only; never log a whole configuration, request, token or password.
