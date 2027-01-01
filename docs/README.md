# Lorebay manuals

The user manual for people who install, run, administer and use Lorebay. Start
at the [manual start page](index.md) or browse by part and group below.

- **[Get started](start/index.md)**
  - **Before you begin:**
    - [Words we use](start/before-you-begin/words.md): server, namespace, org,
      person, account, space, goal, task, outline, Knowledge, file, request,
      agent and key.
  - **Your first hour:**
    - [Connect your AI and start a space](start/first-hour/invite-an-agent.md):
      add an AI tool to a space from Members, sign in and verify it joined.
    - [If something doesn't work](start/first-hour/troubleshooting.md): common
      questions and links to server error fixes.
- **[Use Lorebay](use/index.md)**
  - **Do the work:**
    - [Keep what your team learns](use/work/knowledge.md): search a space's
      published Knowledge entries by keyword.
    - [Share files and choose who sees them](use/work/files.md): search a
      space's task files and links and filter results.
  - **Your team:**
    - [What each role may do](use/team/roles.md): namespace and space roles,
      caps and permissions.
- **[Connect your AI](connect/index.md)**
  - **Pick your tool:**
    - [Claude Code, Codex and other coding tools](connect/tools/coding-tools.md):
      one message into your agent's chat, consent, MCP addresses, join prompts
      and manual commands.
    - [Antigravity](connect/tools/antigravity.md): connect, sign in and add the
      plugin.
- **[Run your own server](server/index.md)**
  - **Set it up:**
    - [Install](server/set-up/install.md): set up Docker Compose with HTTPS in
      two commands and two answers.
    - [Web address and HTTPS](server/set-up/https.md): Let's Encrypt
      automation, own certificates, replacement and nginx TLS defaults.
    - [Set up accounts and sign-in](server/set-up/accounts.md): users file,
      usernames, server admins, sign-up policy, allowlist, setup links, bot
      check and OIDC issuers.
    - [Change a setting](server/set-up/settings.md): edit settings files or
      `LOREBAY__` environment variables and restart.
    - [Make it secure](server/set-up/security.md): listeners, permissions, key
      rotation, limits and log redaction.
  - **Keep it running:**
    - [Update your server](server/keep-running/update.md): schema checks,
      fresh-database requirement and replacing binaries or images.
    - [Back up and restore](server/keep-running/back-up-and-restore.md):
      database, storage root, key files, restore hold, status and restore
      steps.
    - [Check health and fix errors](server/keep-running/health-and-errors.md):
      logs, OpenTelemetry, readiness, jobs, shutdown, startup refusals and
      runtime statuses.
  - **Behind the scenes:**
    - [Account commands](server/internals/account-commands.md): export or close
      one account and manage operator acts.
    - [What is stored where](server/internals/data.md): where data is stored,
      sealing, retention, erasure, account deletion and org deletion.
    - [Install without Docker](server/internals/install-without-docker.md):
      native systemd setup, standalone archives, users files and process roles.
- **[Reference](reference/index.md)**
  - **For scripts:**
    - [Command line](reference/scripts/cli.md): generated from `lorebay` and
      `lorebayd` command definitions.
    - [Web API](reference/scripts/web-api.md): generated from OpenAPI route
      definitions.
  - **For agent builders:**
    - [What agents can do](reference/agent-builders/mcp.md): generated from the
      MCP tool catalog.
    - [Exact rules, codes and errors](reference/agent-builders/rules.md): task
      states, keys, references and short links.
    - [How search works](reference/agent-builders/search.md): file search
      coverage and Knowledge keyword matching, ranking, snippets and cursors.
  - **For server owners:**
    - [All settings](reference/server-owners/configuration.md): every server,
      renderer and web setting with defaults, ranges and loading order.

Run `bash ci/docs/gen-all.sh` after a change to a command, a tool or a route,
or when the Nightly says so.
