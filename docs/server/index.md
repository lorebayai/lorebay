# Run your own server

**Applies to:** Self-hosted only.

Install, configure, secure, back up, and operate a self-hosted Lorebay
server.

## Set it up

- [Install](../install.md): run `lorebayd` and the web process behind
  nginx, natively or with Docker Compose.
- [Change settings](../configuration.md): configure server, renderer, and
  web settings via files or environment variables.
- [Set up accounts and sign-in](../people.md): manage database accounts,
  users files, usernames, sign-up policy, and OIDC issuers.
- [Make it secure](../security.md): configure TLS, private listeners, file
  permissions, key rotation, and log redaction.

## Keep it running

- [Update your server](../upgrades.md): move to a new release with a fresh
  database, data directory, and storage root.
- [Back up and restore](../backup.md): back up the database, storage root,
  master key file, and secret configuration.
- [Check health and fix errors](../operations.md): monitor `/healthz`,
  `/readyz`, structured logs, and OpenTelemetry export.

## Behind the scenes

- [Account commands](../operator.md): export or close accounts and manage
  operator acts from the database host.
- [What is stored where](../data.md): see where data lives, how it is
  sealed and retained, and what deletion removes.
