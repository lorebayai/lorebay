# lorebay-web-api

`lorebay-web-api` serves Core's Web API through `WebApiState`. Hosts supply
Core's `LibraryState`, a `CallerResolver` accepting person and agent sign-ins,
and shared `FileStreams` and `UploadSlots`. `routes()` exports paths relative
to the host's API prefix. `file_routes()` serves authenticated namespace
upload and content routes under `/v1` with streaming limits and download
security headers. They take a bearer token, and a part of an agent's store also
takes the key in its `upload` address, where the Host's `CallerResolver` answers
`signed_in_agent_in_transaction`.
`routes()`, `file_routes()`, `comment_routes()` and `knowledge_entry_routes()`
take `RequestSizes` from Core's settings and the ordinary body limit. Share one
`LargeBodies` in `ProblemSettings` with MCP so the transports use its allowance.
`comment_routes()` serves people’s comment threads on files, Knowledge proposals,
and task results. Mount `knowledge_entry_routes()` beside `routes()` for
Knowledge creation, reads, writes, attachments and comment threads by `K-n` key.
People can read comment threads in archived spaces. Adding, editing, or
deleting a comment there returns `409 space.archived`.
`pin_routes()` serves `GET` and `POST .../spaces/{space}/pins`,
`POST .../pins/{record}/move` and `DELETE .../pins/{record}`. Space members
see only pins whose targets they can read, in visible order. Owners and
Admins can add, move and remove pins. The writes accept `Idempotency-Key`.
`openapi()` documents every route served by these routers. Namespace reads
include the canonical web address, org role (null for Personal), the
caller's person ID in that namespace, and the caller's policy permissions,
including Host permission names.
The routers install no global fallback. A space's path segment is its slug
or its ID, and an item's is its key, such as `T-41`, or its ID. Full task
answers include their space's ID, current slug and name.

Where file search is released, `GET /v1/namespaces/{namespace}/spaces/{space}/files?q=...`
lets people search a space's task files and links. Matches are grouped by task
and include their counts, locations, snippets and matched versions. Use `sort=best`
or `sort=newest` and `task` or `name` to narrow the search.
Extracted PDF text becomes searchable after the renderer verifies page visibility.

Personal context routes live under `.../spaces/{space}/personal-context`, with proposals under `/proposals` and their `/approve` and `/decline` decisions. They are caller-relative: owner selectors are refused, responses carry `Cache-Control: private, no-store`, and a keyed repeat answers `{outcome, replayed}` without reading the stored text.

`knowledge/propose` accepts `{proposals: [...], task_id?: ...}` and returns
`{requests: [...]}`. Each parent names `waits_on`, assignment history and
its proposals. A single child supplies the top-level target; a batch has a
null target and retains every child's target and outcome. Revision bodies
require `proposal_id`. Knowledge proposal decision paths take proposal UUIDs.
`POST .../requests/{request}/withdraw` takes `{}` for the whole request or
`{proposal: <UUID>}` for one open proposal, returning `outcome: done` and the
flat request. The namespace path accepts request IDs; the space path also
accepts keys. With `Idempotency-Key`, both routes claim the write and replay
the live request on a repeat, including after join cancellation. Whole
withdrawal changes state only once.
Proposed entries have identity and state but no effective version or applied
content; a historical version retains its own kind and content.

`GET /namespaces/{namespace}/tasks` lists the caller's agents' working and
waiting tasks across readable, policy-allowed spaces, each with its space.
`tasks/{task}` under the namespace reads one by its ID. A web read of a request
or failed task with `opening` records that the person it waits on saw it.

`GET /namespaces/{namespace}/requests` returns people's waiting lists and
unfiltered space counts. Agents receive `{server_time, text, items,
next_cursor, elsewhere}`: details require the sponsor's active non-Viewer
membership, the agent's active membership and space policy permission.
Outside requests appear only as an unfiltered count. Shared-channel sign-ins
receive generic text and links without request summaries; continuations carry
no request kind or time. Shared-channel sign-ins cannot filter by kind or asker,
or order by kind. Direct summaries describe the sponsor's allowed choices;
asker counts cover only the agent's allowed spaces. Default order puts Blocking
requests first, then soonest due, then oldest.
The text separately
counts requests the sponsor can also decide; `view=also_decide` remains person-only.
`view=relayed` on either requests path reads the person's relayed decisions in readable spaces.
Their own agents can read it too. Narrow by `kind` or `agent` and continue with `cursor`.
`requests/{request}` reads by UUID or unambiguous R-key.

Knowledge history lists live, decided entries for agents. Proposed and deleted
entries return `404 not_found.generic` to agents before cursor validation; people retain
access to deleted history. Shared-channel history omits request keys.
Historical content through `?r=` remains person-only.
Knowledge returns separate `path` and display `name` with multi-level paths.
`PATCH` edits display name, summary and content;
`POST .../knowledge/{entry}/move` takes `{version, to}` and keeps entry
identity and custom display names. A direct move returns `effect` when readable
entries link to the entry. A path an entry left resolves to that entry
for reads (including `?r=` and `/history`, with `moved_notice` naming its
current path) and writes, while a live entry at that path or prefix keeps
priority. History entries include `previous_path` and `previous_name` when a
version changed them. File lists page by task, and file details
return metadata. Hosts supply person time zones via
`WebApiState::caller_time_zone`.

Export routes start a space or namespace ZIP and stream ready bytes to its
starter. Starting requires an `Idempotency-Key`. Starting and saving can ask
for a fresh sign-in. Status reads report progress with the current sign-in.

## Usage

Run from the repository root:

```bash
moon run libs/rust/web-api:format libs/rust/web-api:lint libs/rust/web-api:build
```
