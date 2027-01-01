# Web address and HTTPS

**Applies to:** Self-hosted only.

Choose how your self-hosted server gets its HTTPS certificate and replace a
certificate without dropping traffic.

## What you need

- A lowercase DNS name pointing at the server (`lorebay-server` requires a DNS
  name; bare IP addresses are covered in
  [All settings](../../reference/server-owners/configuration.md)).
- For your own certificate, a PEM certificate chain and an unencrypted private
  key that match and cover the web address.

## Steps

### Automatic HTTPS with Let's Encrypt

By default, `sudo python3 lorebay-server setup` obtains a certificate from Let's
Encrypt over port `80` and installs a `lorebay-server-renew.timer` systemd unit
that renews it twice daily and reloads nginx automatically.

### Your own certificate

1. Pass `--certificate` and `--key` to setup:

```bash
sudo python3 lorebay-server setup --certificate /path/to/cert.pem --key /path/to/key.pem
```

2. Replace the certificate later from `/srv/lorebay/deploy` with one line:

```bash
sudo python3 -B common/replace-certificate.py --domain DOMAIN --certificate /srv/new.pem --key /srv/new-key.pem --directory /srv/lorebay/tls --container lorebay-nginx-1
```

On a native install without Docker, omit `--directory` and `--container` (see
[Install without Docker](../internals/install-without-docker.md)).

## What you see now

nginx serves `TLSv1.2` and `TLSv1.3` on port `443`, drops mismatched SNI or
`Host` (`444`), and rejects unknown names via `ssl_reject_handshake on`.
`replace-certificate.py` checks the new certificate, validates `nginx -t`,
reloads nginx, verifies the served certificate, and deletes the previous pair
(restoring it on failure).

## If it doesn't work

- **Wrong domain or key mismatch:** Verify the certificate covers the exact
  `DOMAIN` and matches the unencrypted key.
- **Renewal refuses on an own-certificate install:** `lorebay-server renew`
  only renews Let's Encrypt installs; use `replace-certificate.py` above.
- **Nonstandard HTTPS port:** Pass `--connect` with a reachable address that
  serves nginx on port `443` when calling `replace-certificate.py`.
