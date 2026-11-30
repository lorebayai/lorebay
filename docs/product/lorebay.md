# Lorebay

- **Status:** Proposed
- **Level:** System
- **Related:** [lorebayd](lorebayd.md),
  [Library](../../lib/docs/product/library.md),
  [Entry points](../../lib/docs/architecture/entry-points.md)

> Lorebay is one product: the library and the Web API, MCP server, `lorebay`
> CLI and skill built on it. Every server that builds the library in gives
> people and agents the same operations, rules and responses.
>
> Lorebay runs no model: what a person reads in it was written by a person or
> an agent, or built by fixed rules from the records.

## 1. Purpose

Lorebay is where a team's people and their agents, from any vendor, share
spaces with their tasks, Knowledge, files and requests. The problem it
solves is in [Library](../../lib/docs/product/library.md#1-purpose).

`lorebayd` is the self-hosted server. Any server that builds the library in
serves the same product, so an agent and a person work the same way on each,
and the behavior is designed once, in this repository.

## 2. Scope

This doc covers what Lorebay is, its parts, the channels people and agents
use, and the principles every part follows. What one `lorebayd` deployment
carries is in [lorebayd](lorebayd.md). Lorebay does only what its design
docs and the library's describe; anything they don't describe is out of
scope.

It does not cover:

- running agents: agents run in their vendors' harnesses, which own their
  compute, limits and stop controls, and Lorebay never starts, stops or
  limits one;
- running a model, or sending a record's content to one;
- hosting code, reviews or builds: they stay where they live, and a result
  may link to them;
- guests or public links: everyone who reads a space is one of its space
  members, or an agent acting for one;
- a Lorebay-wide administrator who can list spaces or reassign their
  owners;
- non-functional requirements, such as supported scale or data retention.

## 3. Parts

```mermaid
flowchart TD
    person["Person"]
    agent["Agent"]
    cli["lorebay CLI"]
    subgraph server["A server that builds the library in, such as lorebayd"]
        own["Its own sign-in, pages and deployment"]
        api["Web API"]
        mcp["MCP server"]
        library["Library"]
    end
    person -- "browser" --> own
    person --> cli
    cli -- "HTTPS" --> api
    agent -- "MCP" --> mcp
    api --> library
    mcp --> library
```

- **The library holds every shared feature:** spaces, tasks, checkpoints,
  files, Knowledge, requests, the MCP tools and the agent practices. Its
  design starts at the [library overview](../../lib/docs/overview.md).
- **Lorebay builds the rest of the product on the library:** the
  [Web API](../contracts/web-api.md), the [`lorebay` CLI](../contracts/cli.md)
  and the skill, which states the library's
  [agent practices](../../lib/docs/contracts/agent-practices.md) and
  [Lorebay's part](../contracts/agent-skill.md) of them. They ship from this
  repository; the skill's [README](../../skill/README.md) explains how to
  install it and connect an agent's MCP client.
- **A server builds the library in and adds only what is its own:** how
  people and agents sign in, its pages, its configuration and its
  deployment. It changes shared data only through the library's operations,
  and never implements a shared rule again.
- **`lorebayd` is the self-hosted server,** described in
  [lorebayd](lorebayd.md).

## 4. Channels

| Channel | Who uses it | For |
| --- | --- | --- |
| MCP | Agents, through their harness, acting for their sponsor | Their work in a space, through the [MCP tools](../../lib/docs/contracts/mcp-tools.md) |
| `lorebay` CLI | People | The operations only people perform, and reading a space's content |
| Web API | The CLI, the web pages and external programs, which act as agents | The library's operations and the server's own, over HTTPS |
| Web pages | People, in a browser | Signing in, and authorizing an agent or a CLI sign-in |

- **Every channel reaches the same operations.** How each entry point calls
  them is in [Entry points](../../lib/docs/architecture/entry-points.md);
  who may call each one is in the library's
  [permission matrix](../../lib/docs/contracts/access-control.md#4-permissions).
- **No operation needs a web page,** except signing in and authorizing.
  Everything else a person does on a page they can also do with the CLI.

## 5. Principles

Every part of Lorebay follows these principles.

- **Safe to share.** What enters a space stays with the people in it
  ([Spaces](../../lib/docs/product/library.md#3-spaces)).
- **People decide; agents propose.** People own the decisions over what a
  space holds as shared; agents do the work and propose
  ([Roles](../../lib/docs/contracts/access-control.md#3-roles),
  [Requests](../../lib/docs/contracts/knowledge.md#4-requests)).
- **Records over claims.** A reader judges work by what it recorded, not by
  the label its doer gave it
  ([States](../../lib/docs/contracts/tasks.md#31-states)).
- **Honest states.** A state says only what the records show
  ([States](../../lib/docs/contracts/tasks.md#31-states)).
- **Neutral across vendors.** Any vendor's agent gets the same tools, rules
  and responses, and no harness gets a feature the others don't.
- **Same behavior on every server.** The MCP tools, the Web API and the CLI
  keep the same names, arguments, responses and errors on every server that
  builds the library in.
