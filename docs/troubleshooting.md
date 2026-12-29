# Troubleshooting and FAQ

Match the startup message, HTTP status, or symptom below to the fix.

## Startup refusals

| Message or symptom | Cause | Fix |
| --- | --- | --- |
| `written by an earlier release` (`MigrationRefusal::EarlierSchema`) | Database holds an earlier schema (`space_migration`, `seaql_migrations`, `space_artifact`, `m20261201_01_create_tenancy`, or `lorebay_migration` without `space_tenant`). | Start with an empty database. See [Upgrades](upgrades.md). |
| `written by a newer build` (`MigrationRefusal::NewerBuild`) | `lorebay_migration` lists a version this binary does not have. | Run the matching newer release. |
| Unknown configuration keys refused together | Typo or removed key in JSON, dotenv, or `LOREBAY__` env. | Fix or remove the listed keys. (`release.<surface>` only warns and starts.) |
| Refuses `roles` on SQLite, or `in_process` on Postgres | Single-role process on SQLite, or single-role Postgres without Postgres leases/bus. | Run both `serve` and `work` on SQLite; on Postgres, set `jobs.leases = "postgres"` and `live.bus = "postgres"`. |
| Needs at least one Server admin, or `org.bootstrap` error | `server_admins` empty with `org.bootstrap` on, admin missing from `users_file`, or `users_file` set with `org.bootstrap = false`. | List valid usernames in `server_admins`, or disable `org.bootstrap` without a `users_file`. |
| `bases.*` refused | Non-HTTPS URL outside loopback, unreserved first path segment, or overlapping origins (including `bases.previews`). | Use `https://` (or loopback HTTP) and distinct origins. |
| `expected a regular file with mode no wider than 0600` | `storage.key_file` is a symlink, special file, or has group/other bits set. | Replace with a regular file and run `chmod 0600 <key_file>`. |
| Erasure journal lock check error or `NoSuchBucket` | `storage.s3.journal_bucket` check failed or timed out (anything other than `ObjectLockConfigurationNotFoundError`). | Fix the bucket name, Object Lock, IAM permissions, or `capacity.advanced.storage_timeout`. |
| `startup paused because restore marks could not be listed` | Blob store could not list restore marks at startup. | Check storage connectivity and credentials. Server answers health probes and exits after `retry_after.outage` for retry. |
| `install.py` refuses data directory, path, or ports | Non-empty data directory, invalid path characters, writable ancestor, or ports `8080`–`8083` in use. | Use a new empty local directory, absolute `[A-Za-z0-9_./-]` paths, root-owned non-group/other-writable ancestors, and free ports. |

## Runtime statuses and symptoms

| Status or symptom | Cause | Fix |
| --- | --- | --- |
| `503 server.restored` (`exit_code: 8`) | Database is under a restore hold; `/healthz` and `/readyz` still pass. | Inspect with `lorebayd restore status --config /etc/lorebay/lorebayd.json`. This build has no release command. |
| `501 server.feature_unsupported` (`exit_code: 7`) | Route's `release.<surface>` gate is off (for example `pins`, `file_search`, `previews`, `rich_previews`). | Enable the corresponding `release.<surface>` key if intended. |
| `429` with no Lorebay error code or `Retry-After` (native) | Existing nginx config still uses `limit_conn lorebay_connections 200;`. | Change `200` to `640` in `/etc/nginx/conf.d/lorebay.conf`, then run `nginx -t && systemctl reload nginx`. |
| Preview grants return `500`, preview images return `403` | `previews.grant_key` is unset while `previews` is on. | Set `previews.grant_key` to 64 lowercase hex characters and restart. |
| Office uploads fail with `file.scan_unfinished` or `file.store_ended` | Renderer sidecar unreachable/down, or `files.advanced.unfinished_upload` shorter than the retry window. | Check `previews.renderer_url`, `previews.render_source_url`, `render_listen_address`, and renderer logs. |
| `503 render.busy` or `503 render.unavailable` | All renderer slots busy, or sandbox container failed to start. | Check `sandbox.max_concurrent`, `sandbox.docker_host`, `sandbox.image`, and `sandbox.runtime`. |
| Agent ask for approval is refused | `web_process_url` unset or web process unreachable. | Start `lorebay-web` / `web` and set `web_process_url`. |
| Password recovery or sign-up confirmation fails | Notifier does not offer Security email. | Configure `notifier.security_from` and delivery credentials. |
| Occasional failed proxied requests to web process | `capacity.advanced.proxy.idle` set above `5s` (Node may close the idle socket). | Keep `capacity.advanced.proxy.idle` at `4s` (default) or at most `5s`. |
| All Docker clients share one rate limit | Userland proxy, address-specific publishes, or IPv6 without Docker IPv6 hides real client IPs. | Check nginx access logs for client addresses and fix Docker networking. |

## FAQ

- **Why did `lorebayd rotate-signing-key` leave root-owned SQLite files?**
  Run it as the service user: `runuser -u lorebay -- /opt/lorebay/lorebayd rotate-signing-key --config /etc/lorebay/lorebayd.json` on native, or `docker compose ... exec lorebayd ...` on Compose.
- **Does changing a password hash in `users.yaml` sign people out?**
  No. Remove the username, restart, add it back, and restart to end existing sign-ins and agent sign-ins.
- **Why does `lorebay-web` exit with status `143` on stop?**
  Clean `SIGTERM` exit from Node.js; `lorebay-web.service` sets `SuccessExitStatus=143`.
- **Where are the configuration keys documented?**
  Web settings are in [configuration.md](configuration.md); server settings are in [services/daemon/README.md](../services/daemon/README.md#configuration).
