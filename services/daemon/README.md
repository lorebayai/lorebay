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
HOLD_ID=$(lorebayd restore hold --config /path/to/lorebayd.json)
lorebayd restore status --config /path/to/lorebayd.json
lorebayd restore release "$HOLD_ID" --config /path/to/lorebayd.json
lorebayd account export --help # see docs/server/internals/account-commands.md for export, close, org owner, org delete, finish, cancel, list
lorebayd message send --help # preview, send or resume a message to every verified account
lorebayd record erase --help # preview or erase one task, checkpoint or result field
lorebayd email test --to you@example.com --config /path/to/lorebayd.json
```
Integration tests use Docker for Mailpit.

`serve` is default (`cargo run -p lorebay-daemon --` from source); flags are
optional. Startup runs OSS (`lorebay_migration`) and Host (`lorebayd_migration`)
migrations under one lock; earlier schemas refuse, and an empty database with
the users file recreates accounts. Absent `server_setting` rows start with
unlimited quotas, everyone as creator and admins as ownerless takers (no API
edits them). `readiness` probes `/readyz` on `internal_listen_address` (0/1).
See [the deployment guide](../../deploy/README.md#usage) for hashing/users-file.
After restoring a database, run `restore hold` before starting, inspect with `restore status`, and lift it with `restore release "$HOLD_ID"`. Held servers answer health probes and return `503 server.restored` for other requests; restart them after release. If marks cannot be listed, startup exits after answering health probes so the service manager can retry.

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

See [Configuration reference](../../docs/reference/server-owners/configuration.md) for loading order,
every server key, defaults, ranges and setup sections.

Processes on a shared host need distinct listener addresses. A changed org name
or slug renames the org at next start. Set `bases` to client-reachable
addresses, using HTTPS beyond loopback and reserved first segments (only root
web overlaps). Untrusted proxies share a rate limit. Logs omit secrets; start
logs numbers set. Startup creates the data directory as `0700`; default local
storage adds `blobs/` as `0700`. New SQLite files are `0600`; old modes stay.
`keys` unwraps DB token-signing keys (`0600`; readers can forge, loss refuses
start or rotation). Back up data dir.
