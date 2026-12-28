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

The sidecar image offers these kinds; each converter runs only in the sandbox.
Entry, row and frame counts, the poster's time and page sizes are `output`
defaults.

| Kind | File kinds | Renditions | Converter |
| --- | --- | --- | --- |
| `archive` | archive | `listing`: up to 5,000 entries, all counted, never unpacked; a zip with an encrypted entry, or an archive with encrypted headers, is refused | `bsdtar` |
| `media` | video, audio | video: `still`, the frame at 1 s or the first frame, as JPEG, or PNG when the frame has transparency, at 240, 480 and 960 px; `sprite`, up to 200 frames that each fit inside 160 × 90, 10 a row; `playable`; audio: `playable`. `playable` is MP4 with H.264 and AAC, or M4A with AAC, and empty when the source plays | FFmpeg |
| `page` | web page | `still`: 1,280 × 800 once loaded or after 5 s, with no network, as PNG at 240, 480 and 960 px; `scriptless`: parsed with scripting off, with `script`, `link`, `base` and `http-equiv` `meta` elements, comments, `noscript` wrappers, `srcdoc`, `target`, `ping`, animations that set a link's target and escape characters removed, and the text of a style or other raw-text element emptied when it could read as markup, so a style that quotes a tag in a CSS string loses that text; parsed again to check. Event handlers and `javascript:` URLs stay, so the copy is shown only with scripting off, as `text/html; charset=utf-8` | headless Chromium, html5ever |
| `office` | document, slides, spreadsheet | documents and slides: `still`, `pages` (slides with their hashes), `text`; spreadsheets: `text` (each sheet counted, first 200 rows); all three: `extract`, answered as JSON | LibreOffice, PDFium |
| `pdf` | PDF | `still`: first page as PNG at 240, 480 and 960 px; `pages`: 1,600 px, or 1,000 px to fit the bound, with 160 px strips, and an optional `text` JSON part carrying each page's text, unread flag and hidden runs when it fits within the bound and time (count pages from `facts.pages`) | PDFium |

The PDF text part marks a page `visibility_verified` when the converter can
verify the canvas and glyph paint. It records text that blends into a verified
white canvas as `background_color`. An omitted verification flag defaults to
false. The `unread` flag reports character decoding problems.

An office `text` or `extract` shows a date or time field that updates itself as
`[date]` or `[time]`, and a cell whose formula calls `NOW()` or `TODAY()` as its
formula, such as `=NOW()`.

Every converter program but PDFium, a pinned release, comes from Debian trixie
packages at each image build; html5ever is built into `lorebay-renderer`.

The integration task needs Docker and builds the `lorebay-renderer:test` and
`lorebay-renderer-probe:test` images.

## Configuration

The sidecar reads `.env` from its working directory, and process variables
override it: `LOREBAY_RENDERER__LISTEN_ADDRESS` for the top-level key,
`LOREBAY_RENDERER__<SECTION>__<FIELD>` for the others. One refusal names every
unknown key and wrong value. Startup logs the numbers set.

| Config key | Default | Allowed | Meaning |
| --- | --- | --- | --- |
| `listen_address` | `0.0.0.0:8080` | | HTTP bind address |
| `sandbox.runtime`, `compose_stack` | `runsc`, `false` | `runsc`, `runc` | Docker runtime; `true` allows `runc` for a local stack or CI |
| `sandbox.image`, `docker_host` | `lorebay-renderer:latest`, `unix:///var/run/docker.sock` | | Each sandbox's image; Docker Engine API |
| `sandbox.max_concurrent` | `4` | 1 to 100 | Sandboxes per replica |
| `sandbox.memory` | `4GiB` | `1GiB` to `64GiB` | Each sandbox's; the PDF and style caps grow with it |
| `sandbox.scratch` | half of `memory` | `256MiB` to below `memory` | Scratch space, counted in `memory` |
| `sandbox.cpus`, `processes` | `2`, `512` | 1 to 64, 64 to 4,096 | CPUs, also the converters' threads; processes |
| `sandbox.docker_timeout`, `docker_retry`, `sweep_every` | `5s`, `1s`, `30s` | `1s` to `60s`; `100ms` to `60s`; `1s` to `1h` | A check at start or removal at shutdown; wait after a failed removal; orphan sweep |
| `limits.page_time`, `probe_time` | `15s`, `10s` | `1s` to `35s` | A web page's screenshot; reading a video or audio |
| `limits.source_connect`, `source_read` | `5s`, `10s` | `1s` to `60s` | Opening the source connection; each read |
| `limits.busy_retry_after` | `1s` | `1s` to `60s`, whole | `render.busy`'s `Retry-After`; Lorebay's server waits its own time |
| `limits.largest_source`, `largest_text_source` | `40MB`, `100MB` | `1MB` to `1GB` | Largest source; the second for an `extract` |
| `limits.largest_output`, `request_body` | `100MB`, `2MiB` | `10MB` to `100MB`; `64KiB` to `16MiB` | Lowers a larger request bound; request body |
| `limits.hidden_runs`, `chunks_at_once` | `10000`, `4` | 1 to 10,000; 1 to 64 | Hidden runs a request can give; chunks held for a slow caller |
| `limits.tool_poll` | `20ms` | `1ms` to `1s` | How often the sandbox checks its converter |
| `limits.optional_text_margin` | `2s` | `100ms` to `15s` | Time reserved before the conversion or request deadline to send PDF images without optional text |
| `output.table_rows`, `table_size` | `200`, `1MB` | 1 to 10,000; `10KB` to `1500KB` | Each sheet's rows; all cell text shown |
| `output.text_lines`, `text_size` | `5000`, `1MB` | 1 to 50,000; `10KB` to `2MB` | A document's or deck's text |
| `output.listing_entries`, `listing_paths` | `5000`, `1MB` | 1 to 50,000; `10KB` to `2500KB` | An archive's entries and path bytes |
| `output.page_side`, `small_page_side`, `strip_side`, `jpeg_quality` | `1600`, `1000`, `160`, `82` | 320 to 4,096, the second at most the first; 80 to 480; 1 to 100 | Long sides of a page, a page over the bound and its strip; each JPEG |
| `output.video_width`, `video_height` | `1280`, `720` | 320 to 3,840; 240 to 2,160 | Largest transcoded video |
| `output.poster_at`, `sprite_every`, `sprite_frames` | `1s`, `1s`, `200` | `0s` to `60s`; `100ms` to `60s`; 1 to 200 | The poster's frame; a video's sheet of frames |
| `output.min_visible_font_pt` | `3` | 1 to 12 | Smallest PDF font size treated as visible text, in points |

`output` covers what the renderer converts; the server shows CSV and plain text
itself, at 200 rows or 5,000 lines. A source over its limit is refused with 422
`render.unrenderable`, reason `source_too_large`. When all slots are occupied or
shutdown interrupts a render before its response starts, the sidecar returns 503
`render.busy` with `Retry-After`. When it can't start a sandbox, it returns 503
`render.unavailable` with `Retry-After: 60`; a Docker failure after that, before
streaming starts, returns 500 `server.internal`. Startup logs an error naming
`sandbox.docker_host` or `sandbox.image` when its check fails and continues
serving.

## Invariants

The sandbox has no network; `runc` runs only with `sandbox.compose_stack`.
