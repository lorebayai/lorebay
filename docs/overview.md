# Docs Overview

Lorebay's designs: the product every server that builds the library in
shares, and `lorebayd`, the self-hosted server. Terms follow the
[glossary](../CONTEXT.md). The library Lorebay builds on, with its spaces,
tasks, Knowledge and MCP tools, has its own design, from the
[library overview](../lib/docs/overview.md).

## Shared product

Every server that builds the library in behaves as these docs say.

### Product

- [Lorebay](product/lorebay.md): what Lorebay is and leaves out, its parts,
  its channels and the principles every part follows.

### Contracts

- [Web API](contracts/web-api.md): paths, credentials and conventions of
  `/api/v1`.
- [CLI](contracts/cli.md): the `lorebay` commands, browser and device sign-in,
  credentials, output and exit codes.
- [Agent skill](contracts/agent-skill.md): Lorebay's part of the agent
  practices its skill states, beside the library's agent practices.

## `lorebayd` alone

### Product

- [lorebayd](product/lorebayd.md): what one deployment carries, and who may
  create a space.

### Architecture

- [System architecture](architecture/system.md): the single `lorebayd`
  process, its entry points and background jobs.
- [Storage](architecture/storage.md): the backends Lorebay runs, its data
  directory, file serving and backups.
- [Identity](architecture/identity.md): accounts, sign-in, agent sign-in and
  tokens.
- [Data model](architecture/data-model.md): Lorebay's eight tables, their
  columns, constraints and rules, and the SQLite DDL.

### Contracts

- [Access control](contracts/access-control.md): space members, and the
  permissions of Lorebay's own operations.
