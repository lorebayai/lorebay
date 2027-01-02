# Run your own server

**Applies to:** Self-hosted only.

Install, configure, secure, back up, and operate a self-hosted Lorebay
server.

## Set it up

- [Install](set-up/install.md): set up Docker Compose with HTTPS in two commands
  and two answers.
- [Web address and HTTPS](set-up/https.md): Let's Encrypt automation, own
  certificates, replacement and nginx TLS defaults.
- [Set up accounts and sign-in](set-up/accounts.md): manage database accounts,
  users files, usernames, sign-up policy, and OIDC issuers.
- [Change a setting](set-up/settings.md): edit settings files or `LOREBAY__`
  environment variables, and see
  [All settings](../reference/server-owners/configuration.md) in For developers.
- [Make it secure](set-up/security.md): configure private listeners, file
  permissions, key rotation, and log redaction.

## Keep it running

- [Update your server](keep-running/update.md): move to a new release with a
  fresh database, data directory, and storage root.
- [Back up and restore](keep-running/back-up-and-restore.md): back up the
  database, storage root, master key file, and secret configuration, and restore
  from a backup.
- [Check health and fix errors](keep-running/health-and-errors.md): monitor
  `/healthz`, `/readyz`, structured logs, OpenTelemetry export, startup
  refusals, and runtime statuses.

## Behind the scenes

- [Account commands](internals/account-commands.md): export or close accounts
  and manage operator acts from the database host.
- [What is stored where](internals/data.md): see where data lives, how it is
  sealed and retained, and what deletion removes.
- [Install without Docker](internals/install-without-docker.md): native
  systemd setup, standalone archives, users files and process roles.
