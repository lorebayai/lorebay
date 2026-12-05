# lorebay-renderer

`lorebay-renderer` provides the `PreviewRenderer` port, the `RendererClient`
HTTP adapter, and a sidecar that renders PDF previews. The default,
`NoPreviews`, offers no renderer kinds, so files show plain previews.

## Usage

Run these commands from the repository root.

```bash
moon run libs/rust/renderer:format libs/rust/renderer:lint libs/rust/renderer:build
moon run libs/rust/renderer:test
moon run libs/rust/renderer:integration
moon run libs/rust/renderer:integration-postgres
docker build --file libs/rust/renderer/Dockerfile --tag lorebay-renderer:latest .
cargo run --locked --package lorebay-renderer --features sidecar -- serve
```

The `sidecar` feature builds the `lorebay-renderer` binary. Its default
command, `serve`, exposes `POST /v1/renders` and `GET /openapi.json`. A Host
can create a `RendererClient` with the sidecar's base URL and its offered
kind, `PreviewKind::Pdf`. The sidecar fetches the source with the request's
render grant. A source connection has 5 seconds to open and 10 seconds
to produce each read. The sidecar starts a fresh container from
`sandbox.image` that runs
`lorebay-renderer convert`. The converter reads the job and source bytes on
stdin and writes a head line and rendition pack on stdout. The HTTP response
streams the pack and finishes with its facts in the `Lorebay-Facts` trailer.

The `pdf` kind offers two renditions.

- `still` packs first-page PNGs at widths of 240, 480, and 960 px.
- `pages` packs views of every page at a 1,600 px long side, with 160 px
  strips. It tries 1,000 px views if the pack exceeds the request's byte bound.

The integration tasks need Docker and build the `lorebay-renderer:test` and
`lorebay-renderer-probe:test` images.

## Configuration

The sidecar reads `.env` from its working directory. Process variables
override it. Use `LOREBAY_RENDERER__LISTEN_ADDRESS` for the top-level key and
`LOREBAY_RENDERER__<SECTION>__<FIELD>` for nested keys. Unknown keys are refused.

| Config key               | Environment variable                        | Default                       | Meaning                               |
| ------------------------ | ------------------------------------------- | ----------------------------- | ------------------------------------- |
| `listen_address`         | `LOREBAY_RENDERER__LISTEN_ADDRESS`          | `0.0.0.0:8080`                | HTTP bind address                     |
| `sandbox.runtime`        | `LOREBAY_RENDERER__SANDBOX__RUNTIME`        | `runsc`                       | Docker runtime, `runsc` or `runc`     |
| `sandbox.compose_stack`  | `LOREBAY_RENDERER__SANDBOX__COMPOSE_STACK`  | `false`                       | Allows `runc` for a local stack or CI |
| `sandbox.image`          | `LOREBAY_RENDERER__SANDBOX__IMAGE`          | `lorebay-renderer:latest`     | Image each sandbox runs               |
| `sandbox.docker_host`    | `LOREBAY_RENDERER__SANDBOX__DOCKER_HOST`    | `unix:///var/run/docker.sock` | Docker Engine API address             |
| `sandbox.max_concurrent` | `LOREBAY_RENDERER__SANDBOX__MAX_CONCURRENT` | `4`                           | Sandboxes per replica, at least one   |

When all slots are occupied or shutdown interrupts a render before its
response starts, the sidecar returns 503 `render.busy` with `Retry-After: 1`.
Docker failures before streaming starts return 500 `server.internal`.
Startup logs an error naming `sandbox.docker_host` or `sandbox.image` when
its check fails and continues serving.

## Invariants

The sandbox has no network; `runc` runs only with `sandbox.compose_stack`.
