# Install

**Applies to:** Self-hosted only.

Set up a self-hosted Lorebay server with Docker Compose and HTTPS in two
commands and two answers. To install without Docker, see
[Install without Docker](../internals/install-without-docker.md).

## What you need

- An `x86_64` Linux server with Docker (with Compose), Python 3.11+, and
  OpenSSL.
- A lowercase DNS name pointing at the server.
- Ports `80` and `443` open and free.

## Steps

1. Download the setup script:

```bash
curl -fLO https://github.com/lorebayai/lorebay/releases/latest/download/lorebay-server
```

2. Run setup as root (to supply your own certificate instead of Let's Encrypt,
   see [Web address and HTTPS](https.md)):

```bash
sudo python3 lorebay-server setup
```

3. Type your server's web address when asked.
4. Type a username for the first Server admin when asked.
5. Open the printed setup link in your browser.
6. Choose a password and save it.

## What you see now

The terminal prints `Lorebay is running at https://….`, the setup link, and
`Open it to choose your password.`; opening the link signs you in and opens
**Home** as a Server admin.

## If it doesn't work

- **Address check fails:** Point the DNS name at this server, wait for DNS to
  propagate, and run setup again.
- **Port 80 or 443 is in use:** Stop the service using that port and run setup
  again.
- **Docker is missing:** Install Docker Engine with Compose, then run setup
  again.
- **Let's Encrypt refuses:** Confirm port `80` is reachable from the internet
  and you have not hit a rate limit, or pass `--certificate` and `--key` (see
  [Web address and HTTPS](https.md)).
- **Setup link ended:** Run `sudo lorebay-server restart` once it expires to
  print a new link, or add the username to `resets` in
  `/srv/lorebay/server/settings/lorebayd.json` and restart.
