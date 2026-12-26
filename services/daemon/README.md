# lorebayd

The Lorebay server serves Web API and MCP tools and proxies web pages to the
web process. Product identity lives here; the library owns spaces and MCP tools.

## Usage

Run from the repo root:

```bash
moon run services/daemon:format services/daemon:lint services/daemon:build services/daemon:test services/daemon:integration services/daemon:integration-postgres
lorebayd hash-password < /path/to/password.txt
lorebayd --config /path/to/lorebayd.json --dotenv /path/to/lorebayd.env
lorebayd readiness --config /path/to/lorebayd.json --dotenv /path/to/lorebayd.env
lorebayd allowlist add you@example.com --config /path/to/lorebayd.json
lorebayd rotate-signing-key --config /path/to/lorebayd.json
```

`serve` is default (`cargo run -p lorebay-daemon --` from source); flags are
optional. Startup runs OSS (`lorebay_migration`) and Host (`lorebayd_migration`)
migrations under one lock; earlier schemas refuse, and an empty database with
the users file recreates accounts. Absent `server_setting` rows start with
unlimited quotas, everyone as creator and admins as ownerless takers (no API
edits them). `readiness` probes `/readyz` on `internal_listen_address` (0/1).
See [the deployment guide](../../deploy/README.md#usage) for hashing/users-file.

Regenerate `lorebayd_users_file_account` from disposable Postgres 18:

```bash
docker run -d --rm --name lorebayd-pg -e POSTGRES_USER=entity_generator -e POSTGRES_PASSWORD=entity_generator -e POSTGRES_DB=entities -p 127.0.0.1::5432 postgres:18
export DATABASE_URL="postgres://entity_generator:entity_generator@127.0.0.1:$(docker port lorebayd-pg 5432/tcp | awk -F: '{print $NF}')/entities"
until docker exec lorebayd-pg pg_isready -q -U entity_generator -d entities; do sleep 1; done
d=$(mktemp -d); LOREBAY__DATABASE_URL="$DATABASE_URL" LOREBAY__DATA_DIRECTORY="$d" LOREBAY__IDENTITY__HASH_KEY=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef LOREBAY__LISTEN_ADDRESS=127.0.0.1:0 LOREBAY__INTERNAL_LISTEN_ADDRESS=127.0.0.1:0 LOREBAY__RENDER_LISTEN_ADDRESS=127.0.0.1:0 LOREBAY__ORG__BOOTSTRAP=false cargo run -p lorebay-daemon & p=$!
while kill -0 "$p" 2>/dev/null && ! docker exec lorebayd-pg psql -U entity_generator -d entities -tAc "SELECT 1 FROM lorebayd_migration LIMIT 1" 2>/dev/null | grep -q 1; do sleep 1; done
kill "$p" && wait "$p" 2>/dev/null || true; rm -rf "$d"
sea-orm-cli generate entity --compact-format --with-prelude none --tables lorebayd_users_file_account -o services/daemon/src/entity && cargo fmt -p lorebay-daemon && docker stop lorebayd-pg
```

## Configuration

`release.rich_previews` is on; Public 404s `preview[/text|/listing]` & grants.

Values load from defaults, the `--config` JSON file, the `--dotenv` file and
`LOREBAY__` environment variables, in that order. Names are case-insensitive;
section paths use `__`, e.g. `LOREBAY__IDENTITY__HASH_KEY`. Unknown keys
refuse startup together (`release.<surface>` warns and starts). Dotenv
substitutions use earlier assignments and supplied environment values; loading
changes no process environment. Relative paths use the working directory. The device request lifetime and poll interval each accept 1..315360000 seconds.

| Key | Default | Values |
| --- | --- | --- |
| `database_url` | Required | Secret file-backed `sqlite:` or Postgres URL (TCP host or Unix socket); [SQLite durability and backups](../../deploy/README.md#usage) |
| `roles` | `["serve", "work"]` | Nonempty list: `serve` opens Public and Internal; `work` opens Render and Internal for health and runs jobs; one role alone needs Postgres and both `jobs.leases` and `live.bus` at `postgres` ([process layouts](../../libs/rust/server/README.md#configuration)) |
| `listen_address`, `internal_listen_address`, `render_listen_address` | `127.0.0.1:8080`, None, None | Public IP and port; Internal's (required) and Render's (required when roles include `work`); 0 selects a free port |
| `data_directory` | `data` | Nonempty directory for signing keys and local files |
| `users_file`, `server_admins`, `resets`, `reach` | Unset, `[]`, `[]`, `false` | When `users_file` is unset, the database keeps the accounts. Unless `org.bootstrap` is off, `server_admins` (JSON config only) must list at least one Server admin as `{"name", "username"}`, each username once and in the users file where one is set, or start refuses. Each start joins or promotes them as org admins and demotes no one. On database accounts it makes missing accounts, refuses a username another account holds, and prints a setup link on stdout to each admin with no password and no live link. Each username in `resets` has that admin's password and sign-ins reset, once. Each start and role change gives every org admin, and no one else, `takes_ownerless` `first` and, while `reach` is on, `reach` into every space. An admin `server_admins` names can't be demoted or removed |
| `web_process_url` | None | HTTP(S) upstream origin (default ports normalize) for streamed Public web fallback; unset serves no page, so agents' asks for approval are refused; native health and API/MCP win; Internal/Render never forward |
| `bases.web` | `http://127.0.0.1:8080` | Public web base; omission logs one notice |
| `bases.api` | Web origin + `/api` | Web API `/v1`, OAuth protocol and issuer base; stock Docker/native nginx covers default bases only: custom API prefixes require updating the content upload location and the device per-caller map in [nginx.conf.in](../../deploy/common/nginx.conf.in), then validating with `nginx -t` and reloading nginx |
| `bases.mcp` | Web origin + `/mcp` | Base of each namespace's MCP address, `<base>/<namespace>/<id>`, and allowed Origin |
| `bases.previews` | None | Separate-domain base for public `/previews/…` paths, without `exit_code`: `{token}/still/{width}`, `/display`, `/pages/{n}[/strip]` and `/sprite` serve a grant's images (501 with `previews` off), and `/media`, `/live`, `/tab` and `/tab/renewals` its media, isolated frame and tab (501 with `rich_previews` off); omission uses the web base, and sharing another base's origin refuses start. The shipped [nginx.conf.in](../../deploy/common/nginx.conf.in) hides tokens only under `/previews/`, so a base with its own path needs that map and location changed |
| `help_email`, `default_language` | None, `en` | Email address for help, given by discovery to anyone who reaches the server; the web's "Email us" writes to it and isn't shown without it. A value that isn't an email address refuses start. `default_language` is an offered language that discovery gives, for pages whose browser asks for none; an unoffered one refuses start |
| `org.name`, `org.slug`, `org.bootstrap` | `Our organization`, `team`, `true` | The name takes 1..100 characters, with at least one non-whitespace character. The slug takes 1..63 lowercase ASCII letters, digits or hyphens, starting and ending with a letter or digit; words on the [shared reserved list](../../libs/rust/types/src/reserved.rs), all one- or two-character words and values with the shape of an ID (a UUID) are refused. `org.bootstrap` set off refuses a users file |
| `audit` | `false` | On keeps an audit log for every org; a Personal namespace keeps none |
| `identity.hash_key` | Required | 64 lowercase hex characters; generate once, share across processes, refused if missing |
| `identity.issuers` | `[]` | Outside issuers use `issuer`, `jwks_uri`, `audience`, `claims.session` (`sid`), `claims.amr` (`amr`), `claims.name` (`["name"]`), `claims.username` (`["preferred_username"]`), and `emails_verified` (`false`), over HTTPS or loopback HTTP. `claims.name` and `claims.username` are each a list, a claim then object members, such as `["user_metadata","name"]`, and only suggest a new account's names. Enable `emails_verified` only if every accepted token without the claim carries an address confirmed at that moment, including after refresh or a change of address and across every supported sign-in method. A vouched address can open an existing account before sign-up policy runs. Set `claims.fresh_methods` (default `[]`) to issuer-documented first-factor names. Enable `claims.fresh_auth_time` (default `false`) only if the issuer documents `auth_time` as the sign-in time for string methods. The server rejects empty names, names longer than 64 bytes, and any case of `agent_sign_in`, `anonymous`, `cli_sign_in`, `email_change`, `email_link`, `email_otp`, `invite`, `magiclink`, `mca`, `mfa`, `otp`, `recovery`, `refresh`, `sms`, `token_refresh`, and `totp`. It also rejects `fresh_auth_time` without any methods. |
| `identity.fresh_sign_in_for`, `identity.cli_code_sign_in_within`, `identity.agent_use_saved_every` | `0s`, `12h`, `1m` | Durations with `ms`, `s`, `m`, `h` or `d`. The action window accepts `0s` through `3650d`; the CLI code window and the save interval accept `1s` through `3650d`. The boundary age counts. At zero, a sign-in given for the refused action can take that write once under its first key, within 10 minutes, or read the same content until the challenge expires. The save interval is how often an agent sign-in's last use is saved, never used above half of `timers.sign_in_unused` or `timers.sign_in_disconnect`; a failed save never fails the call. |
| `identity.sign_up`, `identity.sign_up_rate_limit`, `identity.sign_up_rate_window_seconds`, `identity.emails_per_address_per_day` | `invite_only`, `10`, `3600`, `10` | `open`, `invite_only`, `allowlist` or `closed`; a users file offers no sign-up. The positive limit and window seconds bound sign-ups with a setup link per client address, and confirm-link requests per account and per link. The last is the most emails a day the server sends to one address someone typed; past it nothing is sent and the answer doesn't change |
| `bot_check.provider`, `bot_check.site_key`, `bot_check.secret_key` | `none`, unset keys | [Bot check configuration](../../libs/rust/server/README.md#configuration) |
| `identity.access_token_lifetime_seconds`, `identity.refresh_token_lifetime_seconds` | `900`, `7862400` | 1..315360000 seconds each. A CLI sign-in ends after 90 days unused. The renewal lifetime is a day longer by default, so that rule decides while access tokens live less than a day; a shorter renewal lifetime ends an unused sign-in sooner |
| `identity.registration_rate_limit`, `identity.registration_rate_window_seconds` | `200`, `3600` | Positive count and window seconds. Per client address, the limit allows that many stored client registrations and, counted apart, that many refused as invalid; past either count, every registration from the address waits |
| `identity.registration_client_name_max_bytes`, `identity.registration_redirect_uri_max_bytes`, `identity.registration_body_limit_bytes` | `256`, `2048`, `65536` | Positive byte limits |
| `identity.registration_redirect_uri_limit`, `identity.setup_link_space_limit` | `4`, `20` | Positive counts of redirect URIs and of spaces on one setup link |
| `identity.device_request_lifetime_seconds`, `identity.device_poll_interval_seconds` | `600`, `5` | Seconds; the interval is shorter than the lifetime |
| `identity.device_rate_limit`, `identity.device_rate_window_seconds`, `identity.device_verification_rate_limit`, `identity.device_verification_rate_window_seconds` | `10`, `60`, `10`, `60` | Positive attempts and window seconds |
| `identity.agent_sign_in_limit`, `identity.agent_sign_in_rate_limit` | `25`, `20` | Positive live sign-ins per tenant and hourly starts per account |
| `identity.client_metadata_documents` | `true` | An app may use the `https` address of its client metadata document as its client ID, with no registration. The server reads it over outbound HTTPS from public addresses, without a proxy; set `false` where it can't, so apps register instead |
| `storage.key_file` | `<data_directory>/keys` | Private master-key JSON file |
| `storage.root`, `storage.s3.*` | `lorebay`, unset | [Storage configuration](../../libs/rust/storage/README.md#configuration) |
| `http.trusted_proxies`, `http.accept_language_entries` | `[]`, `10` | Trusted proxy addresses and CIDRs; `Accept-Language` entries read from a request, 1 to 100 |
| `live.bus`, `live.replay_seconds`, `live.replay_margin_ms`, `live.advanced.<name>` | `in_process`, `30`, `2000` | `in_process` or `postgres`; share `postgres` across processes on one Postgres database; single-role Postgres with `in_process` refuses start, naming `live.bus`. The `replay_*` keys bound what a page's stream is sent from before it opened, and the `advanced` keys pace a page's reloads and access checks ([live](../../libs/rust/live/README.md#configuration)) |
| `capacity.<name>`, `capacity.advanced.<name>` | The library's | Pool size, timeouts and body limits: [the server's `capacity` keys](../../libs/rust/server/README.md#configuration) |
| `history.<name>`, `history.advanced.<name>` | The library's | How long records are kept; a shorter time can delete older rows for good at the next cleanup: [the server's `history` keys](../../libs/rust/server/README.md#configuration) |
| `jobs.leases` | `in_process` | `in_process` or `postgres`; use `postgres` across several processes |
| `telemetry.log_filter`, `telemetry.log_format`, `telemetry.otlp_endpoint`, `telemetry.export_every` | `info`, `json`, unset, `10s` | Tracing filter, `json` or `text` stdout logs, optional collector URL and time between exports, `1s` to `3650d` |
| `notifier`, `notifications`, `previews`, `emails` | Empty | Email delivery, unsubscribe keys (`notifications`/`unsubscribe`/`inbox` on; `inbox/counts` and `inbox/mark-read` Internal-only), and `previews.grant_key`/`previews.grant_key_previous` (64 lowercase hex chars; unset logs an error when `previews` is on and refuses grants with 500 and preview images with 403, invalid refuses start; `previews.renderer_url` is the renderer sidecar's origin, and `previews.render_source_url` the one it reads files from (default: the Render listener; a sidecar in its own container needs a `render_listen_address` it can reach and this key); `previews.tab_renewed_every` (`30s`, from `1s` to `59s`) is how often an open tab page renews its grant, which lasts 1 minute) ([notifications](../../libs/rust/notifications/README.md#configuration), which lists `emails.*`, how email is sent) |
| `tasks.<name>`, `tasks.advanced.<name>` | `claim_lease=30m`, `lapse=24h`, `quiet=4h`, `done_shown_for=7d`; advanced `quiet_early=30m`, `quiet_factor=2`, `quiet_samples=5`, `stalled_after=24h`, `goals_done_shown_for=30d`, `goal_items_shown=20`, `links_per_task=100`, `outline_changes=500`, `goal_plan_items=200`, `goal_plan_milestones=50` | Durations from `1s` to `3650d`, but `stalled_after` from `1h` to `30d` and `goals_done_shown_for` from `1d` to `365d`; counts from 1, but `quiet_factor` to 20, `quiet_samples` and `goal_items_shown` to 100, `links_per_task` to 1,000, `outline_changes` from 10 to 5,000, `goal_plan_items` to 200 and `goal_plan_milestones` to 50. `claim_lease` and `quiet` are at most `lapse`, `quiet_early` at most `quiet`; unset, each takes the smaller of its default and that. The plugin renews a claim every 5 minutes, so a shorter `claim_lease` lapses while its agent works |
| `requests.<name>`, `requests.advanced.<name>` | `remind_after=4h`, `undo=10s`; advanced `typical_wait.history=90d`, `typical_wait.until_known=2h`, `typical_wait.samples=10`, `reminder_factor=2`, `answered_shown_for=90d`, `answered_shown=5`, `collapse_after=5` | `remind_after` from `1s` to `3650d`, `undo` from `1s` to `60s`, `history` from `1d` to `365d`, `until_known` from `1m` to `7d`, `answered_shown_for` from `1d` to `3650d`; `samples` from 1 to 1,000, `reminder_factor` from 1 to 20, `answered_shown` and `collapse_after` from 1 to 100. `collapse_after` is the number of open requests past which an agent's count is given |
| `timers.<name>` | `sign_in_unused=45d`, `sign_in_disconnect=90d`, `oauth_client_unused=7d` | Durations with `ms`, `s`, `m`, `h` or `d`, from `1s` to `3650d` |
| `agents.advanced.feed.<name>` | `cards=25`, `changes=5`, `text=200` | `list_feed` MCP bounds: `cards` from 1 to 100, `changes` per card from 1 to 50, `text` characters from 50 to 2,000 |
| `core.agent_activity_saved_every`, `core.check_findings_shown`, `core.kept_slugs_max`, `core.exports_at_once`, `core.export_record_kept`, `core.subtasks_named`, `core.passage_lines_named`, `core.removed_items_named`, `core.scan_bytes_per_character`, `core.other_agent_tasks_named`, `core.upload_store_lifetime`, `core.file_purge_step_rows`, `core.purge_batch_rows`, `core.news_tasks_shown`, `core.news_headlines_shown`, `core.news_at_start_covers`, `core.news_after_pause`, `core.news_tasks_read` | `1m`, `20`, `10`, `2`, `30d`, `10`, `10`, `10`, `6`, `5`, `1h`, `250`, `1000`, `5`, `3`, `3d`, `10m`, `200` | Least time between saves of an agent's last call, a duration from `1s` to `1h`: a task can show "agent silent" up to that much early, it is never used above half of `tasks.advanced.stalled_after`, and a failed save never fails the call. Entries of finding history each goal check shows, newest first; a run of failures counts as one. Old addresses a namespace keeps, past which a change to a new one is refused. Those two are positive whole numbers. Exports one process builds side by side, each of a different namespace, from `1` to `16`. How long an export's record outlasts its file and contents index, so its starter can still learn that it expired, was voided or failed, a duration from `1s` to `3650d`; deleting the account, organization or space removes it sooner. Sub-tasks an agent's read of a task names before it counts the rest, from `1` to `100`. Matching lines a refused ambiguous passage quote names before it counts the rest, from `1` to `100`. Removed items a refused text names before it counts the rest, from `1` to `100`. Bytes per allowed character scanned before a text is refused as too long, from `4` to `32`. Tasks of a person's other agents a session start names before it counts the rest, from `1` to `100`. How long a started file upload and its address last, a duration from `1s` to `24h`; a file not reported by then is uploaded again. Files or versions one step of a deletion reads, from `1` to one below the batch size. Rows of Home one step of a space's or record's deletion takes, and the most rows one step takes for files, from `2` to `1000`. The last five bound what an agent is told of others' work in a space. Tasks named before the rest are counted, from `1` to `5`. Checkpoint headlines in one task's line, from `1` to `10`. How far a session start reaches back, a duration from `1h` to `30d`. The time without a call after which a tool answer covers every task, from `1m` to `24h`. Tasks one read looks at, from `10` to `1000` |

`LOREBAY__ROLES=serve,work` sets roles in dotenv or env. Processes on a shared
host need distinct listener addresses. A changed org name or slug renames the
org at next start. Set `bases` to client-reachable addresses, using HTTPS beyond
loopback and reserved first segments (only root web overlaps). Untrusted proxies
share a rate limit. Logs omit secrets; start logs numbers set. Startup creates
the data directory as `0700`; default local storage adds `blobs/` as `0700`. New
SQLite files are `0600`; old modes stay. `keys` unwraps DB token-signing keys
(`0600`; readers can forge, loss refuses start or rotation). Back up data dir.
