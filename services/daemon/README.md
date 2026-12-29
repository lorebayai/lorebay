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
lorebayd restore hold --config /path/to/lorebayd.json
lorebayd restore status --config /path/to/lorebayd.json
```

`serve` is default (`cargo run -p lorebay-daemon --` from source); flags are
optional. Startup runs OSS (`lorebay_migration`) and Host (`lorebayd_migration`)
migrations under one lock; earlier schemas refuse, and an empty database with
the users file recreates accounts. Absent `server_setting` rows start with
unlimited quotas, everyone as creator and admins as ownerless takers (no API
edits them). `readiness` probes `/readyz` on `internal_listen_address` (0/1).
See [the deployment guide](../../deploy/README.md#usage) for hashing/users-file.
After restoring a database, run `restore hold` before starting and use
`restore status` to inspect the hold. Held servers pass health probes and answer
other requests with `503 server.restored`. If marks cannot be listed, startup answers health probes and exits so its service manager can retry.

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
| `identity.issuers` | `[]` | Outside issuers use `issuer`, `jwks_uri`, `audience`, `claims.session` (`sid`), `claims.amr` (`amr`), `claims.name` (`["name"]`), `claims.username` (`["preferred_username"]`), and `emails_verified` (`false`), over HTTPS or loopback HTTP. `claims.name` and `claims.username` are each a list, a claim then object members, such as `["user_metadata","name"]`, and only suggest a new account's names. Enable `emails_verified` only if every accepted token without the claim carries an address confirmed at that moment, including after refresh or a change of address and across every supported sign-in method. A vouched address can open an existing account before sign-up policy runs. Set `claims.fresh_methods` (default `[]`) to issuer-documented first-factor names. Enable `claims.fresh_auth_time` (default `false`) only if the issuer documents `auth_time` as the sign-in time for string methods. The server rejects empty names, names longer than 64 bytes, and any case of `agent_sign_in`, `anonymous`, `cli_sign_in`, `email_change`, `email_link`, `email_otp`, `invite`, `magiclink`, `mca`, `mfa`, `otp`, `recovery`, `refresh`, `sms`, `token_refresh`, and `totp`. It also rejects `fresh_auth_time` without any methods. Set `claims.fresh_provider_round_trip` (default `false`) to attest that you accept round trips that can reuse an open issuer session in place of fresh credential entry. With the attestation off, list only methods that require fresh credential entry. The server applies the same claim checks at either setting. A round trip still needs qualifying sign-in timestamps after the refusal. Enable `claims.fresh_without_auth_time` (default `false`) to rely on a listed method's `amr` timestamp without separate `auth_time` proof. The timestamp must reflect the sign-in and stay fixed on refresh. The server rejects this waiver without `fresh_methods` or with `fresh_auth_time`. |
| `identity.sign_up` | `invite_only` | `open`, `invite_only`, `allowlist` or `closed`; a users file offers no sign-up |
| `bot_check.provider`, `bot_check.site_key`, `bot_check.secret_key` | `none`, unset keys | [Bot check configuration](../../libs/rust/server/README.md#configuration) |
| `identity.client_metadata_documents` | `true` | An app may use the `https` address of its client metadata document as its client ID, with no registration. The server reads it over outbound HTTPS from public addresses, without a proxy; set `false` where it can't, so apps register instead |
| `storage.key_file` | `<data_directory>/keys` | Private master-key JSON file |
| `storage.root`, `storage.s3.*` | `lorebay`, unset | [Storage configuration](../../libs/rust/storage/README.md#configuration) |
| `http.trusted_proxies`, `http.accept_language_entries` | `[]`, `10` | Trusted proxy addresses and CIDRs; `Accept-Language` entries read from a request, 1 to 100 |
| `live.bus`, `live.replay_seconds`, `live.replay_margin_ms`, `live.advanced.<name>` | `in_process`, `30`, `2000` | `in_process` or `postgres`; share `postgres` across processes on one Postgres database; single-role Postgres with `in_process` refuses start, naming `live.bus`. The `replay_*` keys bound what a page's stream is sent from before it opened, and the `advanced` keys pace a page's reloads and access checks ([live](../../libs/rust/live/README.md#configuration)) |
| `texts.title`, `texts.note`, `texts.knowledge_entry`, `texts.rules`, `texts.advanced.<name>` | `title=200`, `note=20000`, `knowledge_entry=50000`, `rules=10000`; advanced `name=100`, `about=120`, `summary=500`, `reason=2000`, `brief=4000`, `comment=5000`, `personal_context=2000`, `knowledge_path=200`, `link.address=2KiB`, `link.detail=255B`, `passage=300`, `unit=32` | Character limits on cleaned texts, or UTF-8 byte limits on `link.address` and `link.detail` (up to `2500B` and `1000B`); `org.name` takes `texts.advanced.name`. Only changed text is measured; lowering a limit leaves stored text whole. HTTP body limits also apply |
| `capacity.<name>`, `capacity.advanced.<name>` | The library's | Pool size, timeouts, limits, pages, shutdown, work paces, batch sizes and retry counts: [the server's `capacity` keys](../../libs/rust/server/README.md#configuration). With `proxy.idle` above `5s`, Node may close a connection just as it is used again, and a request fails. |
| `history.<name>`, `history.advanced.<name>` | The library's | How long records are kept; a shorter time can delete older rows for good at the next cleanup: [the server's `history` keys](../../libs/rust/server/README.md#configuration) |
| `sign_in.<name>`, `sign_in.advanced.<name>` | The library's | How long people and command lines stay signed in, and the limits on signing in: [the server's `sign_in` keys](../../libs/rust/server/README.md#configuration) |
| `agents.<name>`, `agents.advanced.<name>` | The library's | How fast agents write, how many tools a person connects, when an unused one is disconnected, how much an agent is shown, and `list_feed` MCP bounds (`feed.cards`, `feed.changes`, `feed.text`): [the server's `agents` keys](../../libs/rust/server/README.md#configuration) |
| `files.<name>`, `files.advanced.<name>` | The library's | The limits on files, previews and exports; raising `inline_upload` or `part_size` needs nginx's two body limits raised too: [the server's `files` keys](../../libs/rust/server/README.md#configuration) |
| `spaces.advanced.<name>` | The library's | The limits of Home, space pages and Knowledge comparison: [the server's `spaces` keys](../../libs/rust/server/README.md#configuration) |
| `jobs.leases` | `in_process` | `in_process` or `postgres`; use `postgres` across several processes |
| `telemetry.log_filter`, `telemetry.log_format`, `telemetry.otlp_endpoint`, `telemetry.export_every` | `info`, `json`, unset, `10s` | Tracing filter, `json` or `text` stdout logs, optional collector URL and time between exports, `1s` to `3650d` |
| `notifier`, `notifications`, `previews`, `emails` | Empty | Database password recovery and sign-up confirmation require a notifier offering Security email (`notifier.security_from` and its delivery credentials). Email delivery, unsubscribe keys (`notifications`/`unsubscribe`/`inbox` on; `inbox/counts` and `inbox/mark-read` Internal-only), and `previews.grant_key`/`previews.grant_key_previous` (64 lowercase hex chars; unset logs an error when `previews` is on and refuses grants with 500 and preview images with 403, invalid refuses start; `previews.renderer_url` is the renderer sidecar's origin, and `previews.render_source_url` the one it reads files from (default: the Render listener; a sidecar in its own container needs a `render_listen_address` it can reach and this key; Office uploads read `/render-sources/stores/{store}` on it whenever Office previews are offered, even with `release.previews` off; Office reports check every `capacity.advanced.paces.office_report_poll` (`50ms` to `2s`, `500ms` by default), capped by the remaining report wait; `capacity.advanced.paces.extract_retry` (`1s` to `1h`, `30s` by default) spaces unreachable attempts; when the renderer stays down, Office uploads fail `file.scan_unfinished` after `capacity.advanced.tries.preview` spaced attempts (default `3`) (longest wait: `(capacity.advanced.tries.preview - 1) × capacity.advanced.paces.extract_retry` rounded up to `capacity.advanced.paces.preview_claim`, plus up to `5 s` per try, `~60–80 s` by default while repeating on `idempotency.in_progress`; `files.advanced.unfinished_upload` shorter than the retry window can end as `file.store_ended` first))) ([notifications](../../libs/rust/notifications/README.md#configuration), which lists `emails.*`, how email is sent) |
| `tasks.<name>`, `tasks.advanced.<name>` | `claim_lease=30m`, `lapse=24h`, `quiet=4h`, `done_shown_for=7d`; advanced `quiet_early=30m`, `quiet_factor=2`, `quiet_samples=5`, `stalled_after=24h`, `goals_done_shown_for=30d`, `goal_items_shown=20`, `links_per_task=100`, `outline_changes=500`, `goal_plan_items=200`, `goal_plan_milestones=50` | Durations from `1s` to `3650d`, but `stalled_after` from `1h` to `30d` and `goals_done_shown_for` from `1d` to `365d`; counts from 1, but `quiet_factor` to 20, `quiet_samples` and `goal_items_shown` to 100, `links_per_task` to 1,000, `outline_changes` from 10 to 5,000, `goal_plan_items` to 200 and `goal_plan_milestones` to 50. `claim_lease` and `quiet` are at most `lapse`, `quiet_early` at most `quiet`; unset, each takes the smaller of its default and that. The plugin renews a claim every 5 minutes, so a shorter `claim_lease` lapses while its agent works |
| `requests.<name>`, `requests.advanced.<name>` | `remind_after=4h`, `undo=10s`; advanced `typical_wait.history=90d`, `typical_wait.until_known=2h`, `typical_wait.samples=10`, `reminder_factor=2`, `answered_shown_for=90d`, `answered_shown=5`, `gate_approvals_shown=10`, `collapse_after=5` | `remind_after` from `1s` to `3650d`, `undo` from `1s` to `60s`, `history` from `1d` to `365d`, `until_known` from `1m` to `7d`, `answered_shown_for` from `1d` to `3650d`; `samples` from 1 to 1,000, `reminder_factor` from 1 to 20, `answered_shown`, `gate_approvals_shown` and `collapse_after` from 1 to 100. `gate_approvals_shown` caps approved asks under each gate on `get_goal`. `collapse_after` is the number of open requests past which an agent's count is given |
| `core.agent_activity_saved_every`, `core.check_findings_shown`, `core.export_record_kept`, `core.subtasks_named`, `core.passage_lines_named`, `core.knowledge_snippet_characters`, `core.knowledge_unused_days`, `core.knowledge_agent_reads_days`, `core.removed_items_named`, `core.scan_bytes_per_character`, `core.other_agent_tasks_named`, `core.news_tasks_shown`, `core.news_headlines_shown`, `core.news_at_start_covers`, `core.news_after_pause`, `core.news_tasks_read` | `1m`, `20`, `30d`, `10`, `10`, `160`, `90`, `14`, `10`, `6`, `5`, `5`, `3`, `3d`, `10m`, `200` | Least time between saves of an agent's last call, a duration from `1s` to `1h`: a task can show "agent silent" up to that much early, it is never used above half of `tasks.advanced.stalled_after`, and a failed save never fails the call. Entries of finding history each goal check shows, newest first; a run of failures counts as one. A positive whole number. How long an export's record outlasts its file and contents index, so its starter can still learn that it expired, was voided or failed, a duration from `1s` to `3650d`; deleting the account, organization or space removes it sooner. Sub-tasks an agent's read of a task names before it counts the rest, from `1` to `100`. Matching lines a refused ambiguous passage quote names before it counts the rest, from `1` to `100`. Characters of an entry's text a Knowledge search shows around a match, from `40` to `1000`. Days without a person or agent read before a Knowledge entry is flagged Unused, from `1` to `3650`. Days of agent reads counted for Knowledge ranking and display, from `1` to `365`. Removed items a refused text names before it counts the rest, from `1` to `100`. Bytes per allowed character scanned before a text is refused as too long, from `4` to `32`. Tasks of a person's other agents a session start names before it counts the rest, from `1` to `100`. The last five bound what an agent is told of others' work in a space. Tasks named before the rest are counted, from `1` to `5`. Checkpoint headlines in one task's line, from `1` to `10`. How far a session start reaches back, a duration from `1h` to `30d`. The time without a call after which a tool answer covers every task, from `1m` to `24h`. Tasks one read looks at, from `10` to `1000` |

`LOREBAY__ROLES=serve,work` sets roles in dotenv or env. Processes on a shared
host need distinct listener addresses. A changed org name or slug renames the
org at next start. Set `bases` to client-reachable addresses, using HTTPS beyond
loopback and reserved first segments (only root web overlaps). Untrusted proxies
share a rate limit. Logs omit secrets; start logs numbers set. Startup creates
the data directory as `0700`; default local storage adds `blobs/` as `0700`. New
SQLite files are `0600`; old modes stay. `keys` unwraps DB token-signing keys
(`0600`; readers can forge, loss refuses start or rotation). Back up data dir.
