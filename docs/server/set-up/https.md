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

2. Replace the certificate later:

```bash
sudo lorebay-server replace-certificate /srv/new.pem /srv/new-key.pem
```

On a native install without Docker, see
[Install without Docker](../internals/install-without-docker.md).

## What you see now

nginx serves `TLSv1.2` and `TLSv1.3` on port `443`, drops mismatched SNI or
`Host` (`444`), and rejects unknown names via `ssl_reject_handshake on`.
Replacing a certificate prints
`Certificate activated and served; previous pair removed`, checks the new
certificate, validates `nginx -t`, reloads nginx, verifies the served
certificate, and deletes the previous pair (restoring it on failure).

## If it doesn't work

- **Wrong domain or key mismatch:** Verify the certificate covers your server
  address and matches the unencrypted key.
- **Renewal refuses on an own-certificate install:** `lorebay-server renew`
  only renews Let's Encrypt installs; use `lorebay-server replace-certificate`
  above.
- **Nonstandard HTTPS port:** Run `deploy/common/replace-certificate.py` from
  `/srv/lorebay/server/release` with `--connect` pointing to an address that
  serves nginx on port `443`.
