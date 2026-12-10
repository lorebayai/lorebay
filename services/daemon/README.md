# lorebayd

The Lorebay server serving web pages, Web API, and MCP tools; product identity
lives here, while the embedded library owns spaces and MCP tools.

## Usage

Run from repo root (`libs/ts/pages:build` is required by Cargo/moon):

```bash
moon run services/daemon:format services/daemon:lint services/daemon:build services/daemon:test services/daemon:integration services/daemon:integration-postgres
lorebayd hash-password < /path/to/password.txt
lorebayd --config /path/to/lorebayd.json --dotenv /path/to/lorebayd.env
lorebayd readiness --config /path/to/lorebayd.json --dotenv /path/to/lorebayd.env
lorebayd allowlist add you@example.com --config /path/to/lorebayd.json
```

`serve` is default (`cargo run -p lorebay-daemon --` from source); flags are
optional. Startup runs OSS (`lorebay_migration`) and Host (`lorebayd_migration`)
migrations under one lock; earlier schemas refuse, and an empty database with
the users file recreates accounts. Absent `server_setting` rows start with
unlimited quotas, everyone as creator and admins as ownerless takers (persisted;
no editor). `readiness` probes `/readyz` on `internal_listen_address` (0/1).
See [the deployment guide](../../deploy/README.md#usage) for hashing/users-file.

Regenerate `lorebayd_users_file_account` from disposable Postgres 18:

```bash
docker run -d --rm --name lorebayd-pg -e POSTGRES_USER=entity_generator -e POSTGRES_PASSWORD=entity_generator -e POSTGRES_DB=entities -p 127.0.0.1::5432 postgres:18
export DATABASE_URL="postgres://entity_generator:entity_generator@127.0.0.1:$(docker port lorebayd-pg 5432/tcp | awk -F: '{print $NF}')/entities"
until docker exec lorebayd-pg pg_isready -q -U entity_generator -d entities; do sleep 1; done
d=$(mktemp -d); LOREBAY__DATABASE_URL="$DATABASE_URL" LOREBAY__DATA_DIRECTORY="$d" LOREBAY__IDENTITY__HASH_KEY=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef LOREBAY__ROLES=serve LOREBAY__LISTEN_ADDRESS=127.0.0.1:0 LOREBAY__INTERNAL_LISTEN_ADDRESS=127.0.0.1:0 cargo run -p lorebay-daemon & p=$!
while kill -0 "$p" 2>/dev/null && ! docker exec lorebayd-pg psql -U entity_generator -d entities -tAc "SELECT 1 FROM lorebayd_migration LIMIT 1" 2>/dev/null | grep -q 1; do sleep 1; done
kill "$p" && wait "$p" 2>/dev/null || true; rm -rf "$d"
sea-orm-cli generate entity --compact-format --with-prelude none --tables lorebayd_users_file_account -o services/daemon/src/entity && cargo fmt -p lorebay-daemon && docker stop lorebayd-pg
```

## Configuration

Values load from defaults, the `--config` JSON file, the `--dotenv` file and
`LOREBAY__` environment variables, in that order. Names are case-insensitive;
section paths use `__`, e.g. `LOREBAY__IDENTITY__HASH_KEY`. Unknown keys
inside a section refuse startup; unknown top-level keys are ignored. Dotenv
substitutions use earlier assignments and supplied environment values; loading
changes no process environment. Relative paths use the working directory.
The device request lifetime and poll interval each accept 1..315360000 seconds.

| Key | Default | Values |
| --- | --- | --- |
| `database_url` | Required | Secret file-backed `sqlite:` or Postgres URL (TCP host or Unix socket) |
| `roles` | `["serve", "work"]` | Nonempty list: `serve` opens Public and Internal; `work` opens Render and Internal for health and runs jobs |
| `internal_listen_address` | None | Required Internal IP and port; 0 selects a free port |
| `render_listen_address` | None | Required when roles include `work`; 0 selects a free port |
| `listen_address` | `127.0.0.1:8080` | IP and port; 0 selects a free port |
| `data_directory` | `data` | Nonempty directory for signing keys and local files |
| `users_file` | Unset | Optional nonempty YAML or JSON users file |
| `web_process_url` | None | HTTP(S) upstream origin (default ports normalize) for streamed Public web fallback; unset forwards nothing; native consent page, health and API/MCP win; Internal/Render never forward |
| `bases.web` | `http://127.0.0.1:8080` | Public web and signed-file base; omission logs one notice; a web prefix also requires moving nginx's `/files/` upload location |
| `bases.api` | Web origin + `/api` | Web API `/v1`, OAuth protocol and issuer base; must share the web origin while serving embedded consent pages; stock Docker/native nginx covers default bases only: custom API prefixes require updating the login, registration, device and verification per-caller maps in [nginx.conf.in](../../deploy/common/nginx.conf.in), then validating with `nginx -t` and reloading nginx |
| `bases.mcp` | Web origin + `/mcp` | MCP endpoint and allowed Origin |
| `bases.previews` | None | Optional preview base; omission serves native `/previews` beneath web |
| `org.name` | `Team` | 1..100 characters, with at least one non-whitespace character |
| `org.slug` | `team` | 1..63 lowercase ASCII letters, digits or hyphens, starting and ending with a letter or digit; words on the [shared reserved list](../../libs/rust/types/src/reserved.rs) and all one- or two-character words are refused |
| `org.bootstrap` | `true` | Off refuses a users file |
| `audit` | `false` | On keeps an audit log for every org; a Personal namespace keeps none |
| `identity.hash_key` | Required | 64 lowercase hex characters; generate once, share across processes, refused if missing |
| `identity.issuers` | `[]` | Outside issuers: `issuer`, `jwks_uri`, `audience`, `claims.session` (`sid`), `claims.amr` (`amr`); HTTPS, or HTTP on loopback |
| `identity.sign_up` | `invite_only` | `open`, `invite_only`, `allowlist` or `closed`; a users file offers no sign-up |
| `identity.access_token_lifetime_seconds`, `identity.refresh_token_lifetime_seconds` | `900`, `2592000` | 1..315360000 seconds each |
| `identity.registration_rate_limit`, `identity.registration_rate_window_seconds` | `10`, `3600` | Positive attempts and window seconds |
| `identity.registration_client_name_max_bytes`, `identity.registration_redirect_uri_max_bytes`, `identity.registration_body_limit_bytes` | `256`, `2048`, `65536` | Positive byte limits |
| `identity.registration_redirect_uri_limit` | `4` | Positive URI count |
| `identity.device_request_lifetime_seconds`, `identity.device_poll_interval_seconds` | `600`, `5` | Seconds; the interval is shorter than the lifetime |
| `identity.device_rate_limit`, `identity.device_rate_window_seconds` | `10`, `60` | Positive attempts and window seconds |
| `identity.device_verification_rate_limit`, `identity.device_verification_rate_window_seconds` | `10`, `60` | Positive attempts and window seconds |
| `storage.key_file` | `<data_directory>/keys` | Private master-key JSON file |
| `storage.root`, `storage.s3.*` | `lorebay`, unset | [Storage configuration](../../libs/rust/storage/README.md#configuration) |
| `http.trusted_proxies` | `[]` | Trusted proxy addresses and CIDRs |
| `jobs.leases` | `in_process` | `in_process` or `postgres`; use `postgres` across several processes |
| `telemetry.log_filter`, `telemetry.log_format` | `info`, `json` | Tracing filter and `json` or `text` stdout logs |
| `telemetry.otlp_endpoint`, `telemetry.export_interval_ms` | Unset, `10000` | Optional collector URL and positive export interval |
| `notifier`, `notifications`, `previews`, `live` | Empty | Owning crate's configuration |
| `upload_url_lifetime_seconds` | `900` | Positive upload and download URL lifetime |
| `upload_size_limit_bytes` | `5000000000` | 1..5000000000 bytes |
| `upload_concurrency_limit`, `upload_idle_timeout_seconds` | `4`, `30` | Positive concurrent upload limit and wait for an upload chunk |
| `file_cleanup_interval_seconds`, `credential_cleanup_interval_seconds` | `3600`, `300` | File and credential cleanup job intervals in seconds |
| `timers.<name>` | `claim_lease=30m`, `quiet=4h`, `quiet_early=30m`, `request_reminder=4h`, `lapse=24h`, `digest=24h`, `sign_in_unused=45d`, `sign_in_disconnect=90d`, `oauth_client_unused=7d` | Whole durations with `s`, `m`, `h` or `d`; 1 second to 3650 days |
| `abandoned_file_lifetime_seconds`, `orphaned_file_lifetime_seconds` | `86400` | Greater than upload URL lifetime; orphan age also exceeds idle timeout |

`LOREBAY__ROLES=serve,work` sets roles in dotenv or the environment. Each
process on a shared host needs distinct listener addresses. A changed org name
or slug renames the org at next start. Set `bases` to the addresses clients
reach. Use HTTPS beyond loopback. Use reserved first segments; only root web may
overlap. Rate limits group IPv4 peers and IPv6 /64s; untrusted proxies share one
budget. Logs omit config and credentials. Startup creates the data directory,
`uploads/` and `agent_files/` as `0700`. Local storage adds `blobs/` as `0700`
only at its default path. New SQLite files use `0600`; existing modes don't
change. `keys` unwraps the database token-signing key (loss refuses start until
that key's row is deleted). `file-url-signing.key` signs file URLs; loss ends
them. Keys are `0600`; readers can forge. Stop and back up the data directory.
