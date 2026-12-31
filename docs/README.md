# Lorebay manuals

The manuals for people who install, run, administer and use Lorebay, and for
developers who extend it. Each line names one manual and links it once it is
written.

- [Antigravity](antigravity.md): connect, sign in and add the plugin.
- [Concepts](concepts.md): server, namespace, org, person, account, space,
  goal, task, outline, Knowledge, file, request, agent and key.
- [Install](install.md): native, Docker Compose, release archives, the two
  processes and loopback access.
- [Configuration reference](configuration.md): every server and renderer
  setting, and the web's list sizes, waits and delays, with defaults and ranges.
- [Files](files.md): searching a space's task files and links, what is indexed
  and who can search.
- [Knowledge](knowledge.md): how keyword search matches, ranks and shows
  snippets, and cursor version changes.
- [People and sign-in administration](people.md): users file, usernames,
  server admins, sign-up policy, allowlist, setup links, bot check, roles and
  OIDC issuers.
- [Upgrades](upgrades.md): schema checks, fresh-database requirement, and
  replacing binaries or images.
- [Backup and restore](backup.md): database, storage root, key files, restore
  hold and status.
- [Monitoring and operations](operations.md): logs, OpenTelemetry, readiness,
  jobs, shutdown and restore marks.
- [Operator commands](operator.md): export or close one account and manage operator acts.
- [Security hardening](security.md): TLS, listeners, permissions, key rotation,
  limits and log redaction.
- [Rules](rules.md): roles and permissions, task states, keys, references, and
  short links.
- [CLI reference](reference/cli.md): generated from `lorebay` and `lorebayd`
  command definitions.
- [MCP tool reference](reference/mcp.md): generated from the MCP tool catalog.
- [Web API reference](reference/web-api.md): generated from OpenAPI route
  definitions.
- [Connect agents](connect-agents.md): one message into your agent's chat,
  consent, the MCP address per namespace, join prompts and manual commands.
- [Connect your AI and start a space](start/invite-an-agent.md): add an AI tool
  to a space from Members, sign in and verify it joined.
- [Extending Lorebay](extending.md): ports, registries, hooks, capabilities,
  release gates and the reference host.
- [Contributing](contributing.md): repository layout, project kinds, crate
  layers, naming conventions and checks.
- [Data and privacy](data.md): where data is stored, sealing, retention,
  erasure, account deletion and org deletion.
- [Troubleshooting and FAQ](troubleshooting.md): startup refusals, HTTP
  statuses, restore holds and common fixes.

Run `bash ci/docs/gen-all.sh` after a change to a command, a tool or a route,
or when the Nightly says so.
