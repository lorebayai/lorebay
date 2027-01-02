# Run your own server

**Applies to:** Self-hosted only.

Install, configure, secure, back up, and operate a self-hosted Lorebay
server.

## Set it up

- [Install](set-up/install.md): run `lorebayd` and the web process behind
  nginx, natively or with Docker Compose.
- [Web address and HTTPS](set-up/https.md): replace TLS certificates and check
  nginx TLS defaults.
- [Set up accounts and sign-in](set-up/accounts.md): manage database accounts,
  users files, usernames, sign-up policy, and OIDC issuers.
- [Change settings](set-up/settings.md): search every setting, then edit the
  settings file or `LOREBAY__` environment variables.
- [Make it secure](set-up/security.md): configure private listeners, file
  permissions, key rotation, and log redaction.

## Keep it running

- [Update your server](keep-running/update.md): move to a new release with a
  fresh database, data directory, and storage root.
- [Back up and restore](keep-running/back-up-and-restore.md): back up the
  database, storage root, master key file, and secret configuration, and restore
  from a backup.
- [Check health and fix errors](keep-running/health-and-errors.md): monitor
  `/healthz`, `/readyz`, structured logs, and OpenTelemetry export.
- [Server error messages](keep-running/server-errors.md): what a refused start
  or an error status means, and how to fix it.

## Behind the scenes

- [Account commands](internals/account-commands.md): export or close accounts
  and manage operator acts from the database host.
- [What is stored where](internals/data.md): see where data lives, how it is
  sealed and retained, and what deletion removes.
