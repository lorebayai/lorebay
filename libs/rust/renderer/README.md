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
image offers. The sidecar fetches the source with the request's render grant and
starts a fresh container from `sandbox.image` that runs
`lorebay-renderer convert`. The converter reads the job and source bytes on
stdin and writes a head line and the rendition on stdout: a rendition pack, or
an extract's bare JSON. The HTTP response streams the pack and finishes with
its facts in the `Lorebay-Facts` trailer. An `extract` answers
`application/json` with the text, its hidden runs and each page's, slide's or
sheet's start offset, and no trailer. A refusal is worded in the request's
`Accept-Language`, in English without one.

Each converter runs in the sandbox. Counts, poster time and page sizes use
the [`output` defaults](../../../docs/reference/server-owners/configuration.md#preview-renderer).

| Kind | File kinds | Renditions | Converter |
| --- | --- | --- | --- |
| `archive` | archive | `listing`: up to [5,000 entries](../../../docs/reference/server-owners/configuration.md#preview-renderer), all counted, never unpacked; a zip with an encrypted entry, or an archive with encrypted headers, is refused | `bsdtar` |
| `media` | video, audio | video: `still`, the frame at [1 s](../../../docs/reference/server-owners/configuration.md#preview-renderer) or the first frame, as JPEG, or PNG when the frame has transparency, at 240, 480 and 960 px; `sprite`, up to [200 frames](../../../docs/reference/server-owners/configuration.md#preview-renderer) that each fit inside 160 × 90, 10 a row; `playable`; audio: `playable`. `playable` is MP4 with H.264 and AAC, or M4A with AAC, and empty when the source plays | FFmpeg |
| `page` | web page | `still`: 1,280 × 800 once loaded or after 5 s, with no network, as PNG at 240, 480 and 960 px; `scriptless`: parsed with scripting off, with `script`, `link`, `base` and `http-equiv` `meta` elements, comments, `noscript` wrappers, `srcdoc`, `target`, `ping`, animations that set a link's target and escape characters removed, and the text of a style or other raw-text element emptied when it could read as markup, so a style that quotes a tag in a CSS string loses that text; parsed again to check. Event handlers and `javascript:` URLs stay, so the copy is shown only with scripting off, as `text/html; charset=utf-8` | headless Chromium, html5ever |
| `office` | document, slides, spreadsheet | documents and slides: `still`, `pages` (slides with their hashes), `text`; spreadsheets: `text` (each sheet counted, first [200 rows](../../../docs/reference/server-owners/configuration.md#preview-renderer)); all three: `extract`, answered as JSON | LibreOffice, PDFium |
| `pdf` | PDF | `still` renders the first page as PNG at 240, 480 and 960 px. `pages` renders at [1,600 px](../../../docs/reference/server-owners/configuration.md#preview-renderer), or [1,000 px](../../../docs/reference/server-owners/configuration.md#preview-renderer) to fit the bound, with [160 px](../../../docs/reference/server-owners/configuration.md#preview-renderer) strips. Count pages from `facts.pages`. When it fits within the bound and time, the `text` JSON part carries each page's text, unread flag, hidden runs and `visibility_verified` when the canvas and glyph paint could be verified. Text that blends into a verified white canvas has a `background_color` hidden run. | PDFium |

An office `text` or `extract` shows a date or time field that updates itself as
`[date]` or `[time]`, and a cell whose formula calls `NOW()` or `TODAY()` as its
formula, such as `=NOW()`.

Every converter program but PDFium, a pinned release, comes from Debian trixie
packages at each image build; html5ever is built into `lorebay-renderer`.

The integration task needs Docker and builds the `lorebay-renderer:test` and
`lorebay-renderer-probe:test` images.

## Configuration

See [Preview renderer configuration](../../../docs/reference/server-owners/configuration.md#preview-renderer)
for `.env` and `LOREBAY_RENDERER__*` loading, keys, defaults and ranges.

`output` covers what the renderer converts; the server shows CSV and plain text
itself, at 200 rows or 5,000 lines.
A source over its limit is refused with 422 `render.unrenderable`, reason
`source_too_large`. When all slots are occupied or shutdown interrupts a render
before its response starts, the sidecar returns 503 `render.busy` with
`Retry-After`. When it can't start a sandbox, it returns 503
`render.unavailable` with `Retry-After: 60`; a Docker failure after that, before
streaming starts, returns 500 `server.internal`. Startup logs an error naming
`sandbox.docker_host` or `sandbox.image` when its check fails and continues
serving.

## Invariants

The sandbox has no network; `runc` runs only with `sandbox.compose_stack`.
