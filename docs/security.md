# Security hardening

Keep TLS termination at nginx, restrict Internal and Render listeners to
private networks or loopback, lock down key file modes, and rotate replaceable
keys while preserving `identity.hash_key`.

## Replace TLS certificates

```bash
# Native nginx
python3 -B /opt/lorebay/deploy/common/replace-certificate.py \
  --domain lorebay.example.com \
  --certificate /srv/inputs/new.pem --key /srv/inputs/new-key.pem

# Docker Compose (from the extracted bundle directory)
set -a; . /srv/lorebay.env; set +a
python3 -B deploy/common/replace-certificate.py \
  --domain "$DOMAIN" \
  --certificate /srv/inputs/new.pem --key /srv/inputs/new-key.pem \
  --directory "$CERTIFICATE_DIRECTORY" \
  --container "$(docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml ps -q nginx)"
```

The script validates the staged pair and `nginx -t`, reloads nginx, checks the
served certificate, and deletes the old pair; failure restores the previous
pair. It always checks port `443`, so when publishing a nonstandard `HTTPS_PORT`
pass `--connect` with a reachable address that serves nginx on port `443`.

Shipped nginx uses `TLSv1.2` and `TLSv1.3`, drops mismatched SNI or `Host`
(`444`), and configures a rejecting `default_server` with
`ssl_reject_handshake on` (always on Compose; on native when no explicit 443
`default_server` exists).

## Listeners and network isolation

| Listener | Config key | Expose | Purpose |
| --- | --- | --- | --- |
| Public | `listen_address` | Behind nginx only | Default API prefix `/api/v1`, OAuth, `/mcp`, `/previews/...`, health and proxied web pages. Returns `404` for Internal-only and preview read/grant routes. |
| Internal | `internal_listen_address` | Never public | Browser session routes, `/v1/namespaces/{namespace}/inbox/counts`, `/v1/namespaces/{namespace}/inbox/mark-read`, `/v1/namespaces/{namespace}/changes` and `/v1/namespaces/{namespace}/spaces/{space}/changes` SSE, health and Internal `/openapi.json`. On a `work`-only process, serves health only. |
| Render | `render_listen_address` | Renderer sidecar only | `/render-sources/{attempt_id}`, plus `/render-sources/stores/{store}` when Office rendering is offered (required when `roles` includes `work`). Set `previews.renderer_url` to the sidecar's origin (otherwise `NoPreviews` is selected and no renderer kinds or store route are mounted). For a sidecar in another container, also set `previews.render_source_url` to the daemon's Render origin reachable from the sidecar and bind `render_listen_address` to a privately reachable address (on Compose, set `LOREBAY__RENDER_LISTEN_ADDRESS` in the `lorebayd` service environment, because env vars override JSON). |

- `bases.*` requires `https://` everywhere except loopback HTTP (`localhost`,
  `127.0.0.0/8`, `::1`).
- Native hosts bind `lorebayd` on `127.0.0.1:8080`–`8082` and `lorebay-web` on
  `127.0.0.1:8083`: use dedicated trusted-user hosts only, because any local
  process can reach loopback without nginx caller limits.
- If running `lorebay-renderer`, keep its sandbox networkless with the default
  `sandbox.runtime = "runsc"`; `runc` requires `sandbox.compose_stack = true`.
  See [libs/rust/renderer/README.md](../libs/rust/renderer/README.md#configuration).

## File and process permissions

- **Native:** `lorebay.service` runs as `lorebay` with `NoNewPrivileges=true`,
  `PrivateTmp=true`, `ProtectSystem=strict`, `ProtectHome=read-only`,
  `UMask=0077`, `InaccessiblePaths=/etc/nginx/lorebay-tls`, and `LoadCredential=`
  for the users file. `lorebay-web.service` uses `DynamicUser=true`,
  `UMask=0077`, and `InaccessiblePaths=/etc/nginx/lorebay-tls <users>`.
- **Compose:** `lorebayd` and `web` run as UID/GID `65532` with `DATA_DIRECTORY`
  `0700` and `USERS_FILE` `0400`.
- **Modes:** data directory and `blobs/` `0700`; SQLite files `0600`;
  `storage.key_file` regular file (no symlink), mode `<= 0600`;
  `/etc/lorebay/lorebayd.json` `root:lorebay` `0640`; `/etc/lorebay/web.env`
  `root:root` `0600`; `/etc/nginx/lorebay-tls` `0700` with key `0600`.

## Rotate keys

1. **Master key file (`storage.key_file`):** JSON with `"version": 1`,
   `"current"` (UUIDv7), and `"masters"` entries `{id, created_at, key}`
   (32-byte base64). Add a new master, set `"current"` to its ID, keep older
   masters to unwrap existing keys, and restart every server (running servers
   read this file once).

2. **Token-signing key:** run as the service user after restarting so no
   root-owned SQLite files are left:

   ```bash
   # Native
   runuser -u lorebay -- /opt/lorebay/lorebayd rotate-signing-key --config /etc/lorebay/lorebayd.json

   # Docker Compose (from the extracted bundle directory)
   docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml exec lorebayd \
     /usr/local/bin/lorebayd rotate-signing-key --config /etc/lorebay/lorebayd.json
   ```

   Running servers reload signing keys via `signing_keys` every 5 seconds.

3. **Other rotatable keys:**
   - `previews.grant_key` and `previews.grant_key_previous`: 64 lowercase hex
     chars each, for rotating grant keys without immediately breaking active
     preview links.
   - `notifications.unsubscribe_keys`: IDs `0`–`255`, base64url of at least 32
     bytes; the highest ID signs new links while all listed keys verify.

**Persistent identity key (`identity.hash_key`):** 64 lowercase hex chars. Do
not rotate it: generate it once, back it up, and restore it unchanged with its
database. Replacing it breaks matching against existing email sign-in and
allowlist records.

**Users file passwords:** change a user's `password_hash` in place and restart;
existing sign-ins and agent sign-ins persist. Reserve removing a username for
deprovisioning: startup calls `remove_member`, which ends space memberships and
can erase Personal context (removing a username listed in `server_admins`
prevents startup). Never reassign a removed username to a new person, because
it selects the previous account ID.

## Limits, proxies, audit and log redaction

- **Public proxy headers:** Public walks `X-Forwarded-For` back through
  `http.trusted_proxies` (nginx sends `X-Forwarded-For $remote_addr`). If the
  resolved client falls inside `http.trusted_proxies`, requests share a bucket
  without a per-client cap.
- **Internal proxy headers:** Internal reads `Lorebay-Client-Address`; when
  missing (or inside `http.trusted_proxies`), requests share a bucket without a
  per-client cap.
- **Web hop count:** `WEB__PROXY__TRUSTED_HOPS` tells the web process how many
  proxy hops to trust and is separate from `lorebayd`'s `http.trusted_proxies`.
- `capacity.connections_at_once` (default `2048`) and `requests_at_once`
  (default `512`) give one client address one quarter each, grouping IPv6 by
  `capacity.advanced.ipv6_group` (default `/64`). Native nginx sets
  `limit_conn lorebay_connections 640;` and
  `limit_req zone=lorebay_device burst=9 nodelay;` (10r/m on
  `POST /api/oauth/device`). Compose sets no nginx per-source `limit_conn`.
- [nginx.conf.in](../deploy/common/nginx.conf.in) caps uploads at `9m` and
  general bodies at `11m`, redacts preview tokens under `/previews/` (custom
  `bases.previews` prefixes need matching rules), and sets
  `error_log /dev/null emerg;` on upload, `/previews/`, and auth/unsubscribe
  page locations. Only Compose adds the loopback `GET /readyz` access-log
  filter.
- Optional controls: `bot_check.provider` (`turnstile` or `hcaptcha`) with site
  and secret keys; `identity.client_metadata_documents = false` where outbound
  HTTPS is blocked; `audit = true` for org audit logs (Personal namespaces keep
  none).
- With S3 erasure journaling (`storage.s3.journal_bucket`), enable Object Lock
  in compliance mode with at least 42 days default retention and grant
  `s3:GetBucketObjectLockConfiguration`, `s3:PutObject`, `s3:ListBucketVersions`
  and `s3:GetObjectVersion`.
