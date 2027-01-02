# For developers

**Applies to:** Lorebay Cloud and self-hosted.

Reference pages for script authors, agent builders, and self-hosted server
owners: exact command flags, HTTP endpoints, MCP tools, rules and error codes,
search behavior, and server settings.

## For scripts

- [Command line](scripts/cli.md): every `lorebay` client command and flag, plus
  self-hosted `lorebayd` commands.
- [Web API](scripts/web-api.md): every public and self-hosted internal HTTP
  endpoint, with authentication and header rules.

## For agent builders

- [What agents can do](agent-builders/mcp.md): every MCP tool an agent can
  call, with required arguments and constraints.
- [Exact rules, codes and errors](agent-builders/rules.md): roles, task states,
  keys, references, short links, problem fields, error codes, and CLI exit
  codes.
- [How search works](agent-builders/search.md): file search coverage and
  Knowledge keyword matching, ranking, snippets, and cursors.

## For server owners

- [All settings](server-owners/configuration.md): self-hosted server, preview
  renderer, and web settings with defaults, ranges, and loading order.
- [Sign-in](server-owners/sign-in.md): sessions, passwords, sign-up and identity providers.
- [Agents](server-owners/ai-agents.md): agent sign-in, connections and limits.
- [Tasks and requests](server-owners/tasks-and-requests.md): claims, quiet tasks, requests and reminders.
- [Spaces and history](server-owners/spaces-and-history.md): spaces, retention and exports.
- [Files](server-owners/files.md): uploads, storage, previews and scans.
- [Email](server-owners/email.md): notifications and email delivery.
- [Text lengths](server-owners/text-lengths.md): how long names and texts may be.
- [Speed and limits](server-owners/speed-and-limits.md): timeouts, capacity and rate limits.
- [Server and web](server-owners/server-and-web.md): addresses, database, telemetry and the web process.
