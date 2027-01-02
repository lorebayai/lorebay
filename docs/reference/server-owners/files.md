# Files

**Applies to:** Self-hosted only.

Each key with its default, allowed values and meaning. To set a `lorebayd` key,
edit `lorebayd.json` or set its `LOREBAY__` variable (nested keys use `__`), then
restart `lorebayd`. [Change settings](../../server/set-up/settings.md) finds a key
by name or word. For the loading order, see [All settings](configuration.md).

## Server

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `files.largest_file` | `100MB` | `1MB` to `5GB` | Largest uploaded file the server accepts (a text file's scan holds about twice its size in memory). |
| `files.largest_preview` | `40MB` | `1MB` to `1GB`, at most `files.largest_file` | Largest file that renders a preview (unset: smaller of `40MB` and `files.largest_file`; raise [`limits.largest_source`](configuration.md#preview-renderer) with it, and `limits.largest_text_source` above `100MB`). |
| `files.export_ready_for` | `7d` | `1h` to `90d` | How long a finished workspace export stays available to download. |
| `files.advanced.trim.candidates` | `100000` | `1` to `100000` | Maximum older versions one trim plan counts; lowering it leaves existing plans whole. |
| `files.advanced.trim.page` | `1000` | `1` to `1000` | Candidates read together while counting versions for a trim. |
| `files.advanced.trim.batch` | `200` | `1` to `200` | Counted versions rechecked per trim step; lowering it leaves existing plans whole. |
| `files.advanced.trim.plan_lasts` | `15m` | `1s` to `24h` | How long a count remains available to start a trim run. |
| `files.advanced.trim.claim_lasts` | `20s` | `1s` to `5m` | Time reserved between trim steps; a claim also includes the write budgets for every batch-reduction attempt. |
| `files.advanced.trim.record_kept` | `30d` | `1s` to `3650d` | How long a finished trim run remains available to read. |
| `files.advanced.inline_upload` | `1MiB` | `64KiB` to `8MiB`, at most `part_size` and `largest_file` | Largest file accepted inside one inline upload call (unset: smallest of `1MiB`, `part_size` and `largest_file`; keep nginx's general limit at least `6 × inline_upload + 64 KiB`). |
| `files.advanced.part_size` | `8MiB` | `5MiB` to `64MiB`, whole `64KiB` frames | Size of one multipart upload part (raise nginx's upload location limit with it). |
| `files.advanced.uploads_at_once` | `4` | `1` to `32` | Concurrent upload parts one caller may stream at once. |
| `files.advanced.unfinished_upload` | `1h` | `1m` to `24h` | How long an upload URL accepts bytes before expiring. |
| `files.advanced.prepared_text` | `30m` | `1m` to `24h` | How long extracted file text waits for its commit write. |
| `files.advanced.scanned_text` | `1MB` | `64KB` to `16MB` | Most extracted text of a file an agent read returns. |
| `files.advanced.largest_comparison` | `1MB` | `64KB` to `16MB` | Largest file version compared as text. |
| `files.advanced.text_index_every` | `5s` | `1s` to `1h` | Interval between indexing committed file text for search. |
| `files.advanced.scanned_pdf.size` | `16MiB` | `1MiB` to `100MiB` | Maximum text and unpacked stream bytes read when scanning a PDF. |
| `files.advanced.scanned_pdf.pages` | `1024` | `1` to `10000` | Maximum PDF pages read for text scanning. |
| `files.advanced.preview_time` | `50s` | `10s` to `50s` | Deadline for rendering one preview. |
| `files.advanced.preview_memory` | `512MB` | `64MB` to `4GB` | Memory limit for the process drawing an image preview. |
| `files.advanced.preview_link.lasts` | `1m` | `10s` to `1h` | How long a preview grant link lasts unless renewed. |
| `files.advanced.preview_link.kept` | `24h` | `2h` to `30d` | How long an expired preview link record is retained. |
| `files.advanced.preview_link.renewed_every` | `30s` | `1s` to `3650d`, below `lasts` | How often an open preview tab renews its grant (unset: smaller of `30s` and half of `lasts`). |
| `files.advanced.preview_work.highlight_line` | `4KiB` | `256B` to `64KiB` | Longest code line syntax-highlighted in a preview. |
| `files.advanced.preview_work.highlight_pieces` | `100000` | `1000` to `1000000` | Maximum syntax-highlighted tokens in one file preview. |
| `files.advanced.preview_work.highlight_time` | `20s` | `1s` to `3650d`, below `preview_time` | Time budget for syntax highlighting (unset: two fifths of `preview_time`). |
| `files.advanced.preview_work.table_cells` | `100000` | `1000` to `1000000` | Maximum cells rendered in a table preview. |
| `files.advanced.preview_work.markdown_depth` | `32` | `4` to `56` | Maximum nested block depth in a Markdown preview. |
| `files.advanced.preview_work.image_side` | `4096` | `512` to `8192` | Longest side of an image preview in pixels. |
| `files.advanced.preview_work.drawing_side` | `1600` | `256` to `8192` | Shortest long side used when rendering a drawing preview in pixels. |
| `files.advanced.preview_work.stack` | `8MiB` | `2MiB` to `32MiB` | Stack size for the image rendering process. |
| `files.advanced.preview_work.leftovers` | `1h` | `10m` to `24h` | How long stopped preview attempt bytes wait before removal. |
| `files.advanced.preview_work.largest_output` | `100MB` | `10MB` to `100MB` | Maximum bytes for a text or image preview (other renditions scale proportionally). |
| `files.advanced.export_time_limit` | `2d` | `1h` to `14d` | Time limit for building one workspace export. |
| `files.advanced.link_people` | `50` | `1` to `500` | Maximum people a single file share link can name. |
| `files.advanced.keep_after_restore` | `35d` | `1d` to `365d` | Delay before deleting files after a restore release. |

## Preview renderer

The renderer reads these as `LOREBAY_RENDERER__` variables; see [Preview renderer](configuration.md#preview-renderer).

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `listen_address` | `0.0.0.0:8080` | Socket address | HTTP bind address for the sidecar server. |
| `sandbox.runtime` | `runsc` | `runsc` or `runc` | OCI container runtime (`runc` requires `sandbox.compose_stack` set to `true`). |
| `sandbox.compose_stack` | `false` | `true` or `false` | Permits `runc` for local Compose stacks or CI without `runsc`. |
| `sandbox.image` | `lorebay-renderer:latest` | Container image reference | Image launched as `lorebay-renderer convert` for each sandbox job. |
| `sandbox.docker_host` | `unix:///var/run/docker.sock` | `unix://` or `http://` Docker API URL | Docker Engine API socket or URL used to start and sweep sandboxes. |
| `sandbox.max_concurrent` | `4` | `1` to `100` | Concurrent converter sandboxes per replica (excess requests receive `render.busy`). |
| `sandbox.memory` | `4GiB` | `1GiB` to `64GiB` | Memory limit per sandbox, including its scratch tmpfs. |
| `sandbox.cpus` | `2` | `1` to `64` | CPUs assigned to each sandbox and converter thread pool. |
| `sandbox.processes` | `512` | `64` to `4096` | Maximum processes and threads allowed inside each sandbox. |
| `sandbox.scratch` | `2GiB` | `256MiB` to below `sandbox.memory` | Tmpfs scratch space per sandbox (unset: half of `sandbox.memory`). |
| `sandbox.docker_timeout` | `5s` | `1s` to `60s` | Timeout for startup Docker checks and shutdown sandbox removal. |
| `sandbox.docker_retry` | `1s` | `100ms` to `60s` | Delay before retrying a failed sandbox removal. |
| `sandbox.sweep_every` | `30s` | `1s` to `1h` | Interval between sweeps that remove orphaned sandboxes. |
| `limits.page_time` | `15s` | `1s` to `35s` | Timeout for Chromium to load and screenshot a web page. |
| `limits.probe_time` | `10s` | `1s` to `35s` | Timeout for `ffprobe` when inspecting video or audio media. |
| `limits.source_connect` | `5s` | `1s` to `60s` | Timeout for opening the source fetch connection. |
| `limits.source_read` | `10s` | `1s` to `60s` | Timeout for each read from the render source. |
| `limits.busy_retry_after` | `1s` | `1s` to `60s`, whole seconds | `Retry-After` header returned with `render.busy` responses. |
| `limits.largest_text_source` | `100MB` | `1MB` to `1GB` | Largest source file accepted for an `extract` job. |
| `limits.largest_source` | `40MB` | `1MB` to `1GB` | Largest source file accepted for every other rendition. |
| `limits.largest_output` | `100MB` | `10MB` to `100MB` | Upper bound clamping any requested rendition output limit. |
| `limits.request_body` | `2MiB` | `64KiB` to `16MiB` | Maximum JSON request body accepted by `POST /v1/renders`. |
| `limits.hidden_runs` | `10000` | `1` to `10000` | Maximum hidden-text runs returned in one response. |
| `limits.chunks_at_once` | `4` | `1` to `64` | Streamed rendition chunks buffered for a slow caller. |
| `limits.tool_poll` | `20ms` | `1ms` to `1s` | Poll interval checking whether a sandboxed converter finished. |
| `limits.optional_text_margin` | `2s` | `100ms` to `15s` | Margin reserved before deadline to emit PDF pages without optional text. |
| `output.table_size` | `1MB` | `10KB` to `1500KB` | Maximum bytes of cell text shown in a spreadsheet preview. |
| `output.table_rows` | `200` | `1` to `10000` | Maximum rows shown per spreadsheet sheet. |
| `output.text_size` | `1MB` | `10KB` to `2MB` | Maximum bytes of text shown for a document or slide deck. |
| `output.text_lines` | `5000` | `1` to `50000` | Maximum lines shown for a document or slide deck. |
| `output.listing_entries` | `5000` | `1` to `50000` | Maximum entries listed for an archive preview. |
| `output.listing_paths` | `1MB` | `10KB` to `2500KB` | Maximum path bytes listed for an archive preview. |
| `output.jpeg_quality` | `82` | `1` to `100` | JPEG quality used for rendered video frames. |
| `output.page_side` | `1600` | `320` to `4096` | Long side of rendered PDF or Office pages in pixels. |
| `output.small_page_side` | `1000` | `320` to `output.page_side` | Smaller long side retried when pages exceed their byte bound (unset: smaller of `1000` and `output.page_side`). |
| `output.strip_side` | `160` | `80` to `480` | Long side of page thumbnail strips in pixels. |
| `output.video_width` | `1280` | `320` to `3840` | Maximum width of transcoded video previews in pixels. |
| `output.video_height` | `720` | `240` to `2160` | Maximum height of transcoded video previews in pixels. |
| `output.poster_at` | `1s` | `0s` to `60s` | Timestamp of the frame captured for a video poster still. |
| `output.sprite_frames` | `200` | `1` to `200` | Maximum frames included in a video sprite sheet. |
| `output.sprite_every` | `1s` | `100ms` to `60s` | Minimum interval between frames in a video sprite sheet. |
| `output.min_visible_font_pt` | `3` | `1` to `12` | Smallest PDF font size treated as visible text, in points. |
| `telemetry.environment` | `production` | Nonempty string | Deployment environment reported as `deployment.environment.name` in OTLP exports. |
| `telemetry.log_filter` | `info` | `EnvFilter` directives | Tracing filter directives applied to stdout logs and exported spans. |
| `telemetry.log_format` | `json` | `json` or `text` | Format used for stdout logs. |
| `telemetry.otlp_endpoint` | unset | HTTP(S) collector base URL | OTLP/HTTP endpoint for exporting traces and metrics (`unset` disables export). |
| `telemetry.export_every` | `10s` | `1s` to `3650d` | Interval between OTLP exports of buffered telemetry. |
| `telemetry.trace_sample_ratio` | `1.0` | `0` to `1` | Fraction of root traces sampled for OTLP export. |
