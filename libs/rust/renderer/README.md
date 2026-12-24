# lorebay-renderer

`lorebay-renderer` provides the `PreviewRenderer` port, the `RendererClient`
HTTP adapter, and a sidecar that renders rich previews. With
`previews.renderer_url` set, the server sends PDF, Office, video, audio, web
page and archive files to the sidecar. Files uploaded before the setting are
sent too, newest first. Without it, `NoPreviews` offers no renderer kinds.

## Usage

Run these commands from the repository root.

```bash
moon run libs/rust/renderer:format libs/rust/renderer:lint libs/rust/renderer:build
moon run libs/rust/renderer:test
moon run libs/rust/renderer:integration
docker build --file libs/rust/renderer/Dockerfile --tag lorebay-renderer:latest .
cargo run --locked --package lorebay-renderer --features sidecar -- serve
```

The `sidecar` feature builds the `lorebay-renderer` binary. Its default command,
`serve`, exposes `POST /v1/renders` and `GET /openapi.json`. A Host can create a
`RendererClient` with the sidecar's base URL and `SIDECAR_KINDS`, the kinds its
image offers. The sidecar fetches the source with the request's render grant. A
source connection has 5 seconds to open and 10 seconds to produce each read. The
sidecar starts a fresh container from `sandbox.image` that runs
`lorebay-renderer convert`. The converter reads the job and source bytes on
stdin and writes a head line and the rendition on stdout: a rendition pack, or
an extract's bare JSON. The HTTP response streams the pack and finishes with
its facts in the `Lorebay-Facts` trailer. An `extract` answers
`application/json` with the text, its hidden runs and each page's, slide's or
sheet's start offset, and no trailer. A refusal is worded in the request's
`Accept-Language`, in English without one.

The sidecar image offers these kinds; each converter runs only in the sandbox.

| Kind | File kinds | Renditions | Converter |
| --- | --- | --- | --- |
| `archive` | archive | `listing`: up to 5,000 entries, all counted, never unpacked; a zip with an encrypted entry, or an archive with encrypted headers, is refused | `bsdtar` |
| `media` | video, audio | video: `still`, the frame at 1 s or the first frame, as JPEG, or PNG when the frame has transparency, at 240, 480 and 960 px; `sprite`, up to 200 frames that each fit inside 160 × 90, 10 a row; `playable`; audio: `playable`. `playable` is MP4 with H.264 and AAC, or M4A with AAC, and empty when the source plays | FFmpeg |
| `page` | web page | `still`: 1,280 × 800 once loaded or after 5 s, with no network, as PNG at 240, 480 and 960 px; `scriptless`: parsed with scripting off, with `script`, `link`, `base` and `http-equiv` `meta` elements, comments, `noscript` wrappers, `srcdoc`, `target`, `ping`, animations that set a link's target and escape characters removed, and the text of a style or other raw-text element emptied when it could read as markup, so a style that quotes a tag in a CSS string loses that text; parsed again to check. Event handlers and `javascript:` URLs stay, so the copy is shown only with scripting off, as `text/html; charset=utf-8` | headless Chromium, html5ever |
| `office` | document, slides, spreadsheet | documents and slides: `still`, `pages` (slides with their hashes), `text`; spreadsheets: `text` (each sheet counted, first 200 rows); all three: `extract`, answered as JSON | LibreOffice, PDFium |
| `pdf` | PDF | `still`: first page as PNG at 240, 480 and 960 px; `pages`: 1,600 px, or 1,000 px to fit the bound, with 160 px strips | PDFium |

An office `text` or `extract` shows a date or time field that updates itself as
`[date]` or `[time]`, and a cell whose formula calls `NOW()` or `TODAY()` as its
formula, such as `=NOW()`.

Every converter program but PDFium, a pinned release, comes from Debian trixie
packages at each image build; html5ever is built into `lorebay-renderer`.

The integration task needs Docker and builds the `lorebay-renderer:test` and
`lorebay-renderer-probe:test` images.

## Configuration

The sidecar reads `.env` from its working directory. Process variables
override it. Use `LOREBAY_RENDERER__LISTEN_ADDRESS` for the top-level key and
`LOREBAY_RENDERER__<SECTION>__<FIELD>` for nested keys. Unknown keys refuse
startup via `Checks`.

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
When it can't start a sandbox, it returns 503 `render.unavailable` with
`Retry-After: 60`; a Docker failure after that, before streaming starts, returns
500 `server.internal`.
Startup logs an error naming `sandbox.docker_host` or `sandbox.image` when
its check fails and continues serving.

## Invariants

The sandbox has no network; `runc` runs only with `sandbox.compose_stack`.
