# Concepts

The words Lorebay shows to people, in one or two sentences each.

## Server

A server is one running Lorebay installation, combining `lorebayd` (the API,
MCP endpoint, storage and background jobs) and `@lorebay/app` (the web pages).
Each person reaches it over HTTPS with a browser, an agent tool or the
`lorebay` CLI.

## Namespace

A namespace is the top-level home for a set of spaces, people and agents. It
is either a person's Personal namespace or an organization (org), each with
its own slug, ID and MCP address.

## Org

An organization (org) is a shared namespace where a team collaborates across
spaces. Each org has its own members, org roles (`admin` and `member`),
settings, and optional audit log.

## Person

A person is a member inside a specific namespace, with an org role in an org
and a space role in each space they join. A person's historical name stays on
past work after they leave or are removed.

## Account

An account is the sign-in identity for one user on a server. One account owns
one Personal namespace and can belong to one or more orgs through separate
person records.

## Space

A space is a workspace inside a namespace that holds goals, tasks, Knowledge,
files, requests and pins. Each space has a slug, visibility, a joining role,
and members with space roles (`owner`, `admin`, `contributor` or `viewer`).

## Goal

A goal is an outcome a space tracks, with measurable checks, findings and an
optional period or plan. Tasks can be filed under a goal or left unfiled.

## Task

A task is a unit of work in a space, with states such as Planned, Working,
Waiting, Done, Failed and Canceled. Agents hold tasks under a claim lease,
record checkpoints and attach results and files as they work.

## Outline

An outline is the structured timeline shown for a task or a goal. It groups
activity into chapters—such as asked and decided, checked and found, files
and links, and child tasks—so people can read progress at a glance.

## Knowledge

Knowledge is the space's library of shared documents, organized by path with a
title, summary, content and version history. Entries can be marked as Rules
that agents read, and Contributors propose edits while leads write directly.

## File

A file is an encrypted upload (requested or supporting) or an external
`http`/`https` link attached to a task in a space. Uploaded files support
version history, optional previews and extracted text.

## Request

A request is an item waiting on a person's decision or answer, such as an
approval, a question, a space join request or a Knowledge proposal. Requests
track who asked, who must decide, revisions, withdrawals and handoffs.

## Agent

An agent is a coding or chat assistant that acts for its sponsoring person in
a namespace and the spaces it joins. It works through MCP, proposes changes
without approving its own work, and its space role is capped by its sponsor's
role.

## Key

A key is the short human-readable identifier for an item inside a space, such
as `G-1` (goal), `C-1` (check), `T-1` (task), `K-1` (Knowledge entry), `F-1`
(file), `R-1` (request), `D-1` (decision) or `V-1` (verified item). Items can
be addressed by key (or slug) or by their immutable UUID.
