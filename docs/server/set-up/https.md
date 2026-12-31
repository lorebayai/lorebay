# Web address and HTTPS

**Applies to:** Self-hosted only.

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
