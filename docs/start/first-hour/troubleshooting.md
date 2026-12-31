# Troubleshooting and FAQ

Match the startup message, HTTP status, or symptom below to the fix. For server
startup refusals and runtime HTTP statuses, see
[Check health and fix errors](../../server/keep-running/health-and-errors.md#startup-refusals).

## FAQ

- **Why did `rotate-signing-key` leave root-owned SQLite files?**
  Run it as the service user (see
  [Security hardening](../../server/set-up/security.md#rotate-keys)).
- **Does changing a password hash in `users.yaml` sign people out?**
  No; existing sign-ins and agent sign-ins persist. Removing a username is for
  deprovisioning only (it ends space memberships, can erase Personal context,
  and breaks startup if listed in `server_admins`), and a removed name must never
  be reassigned to a new person.
- **Why does `lorebay-web` exit with status `143` on stop?**
  Clean `SIGTERM` exit from Node.js; `lorebay-web.service` sets `SuccessExitStatus=143`.
- **Where are the configuration keys documented?**
  Server and renderer settings, and the web's list sizes, waits and delays, are
  in [configuration.md](../../reference/server-owners/configuration.md).
