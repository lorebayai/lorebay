# lorebay-mcp

MCP tools, request cards and Question forms with sealed retries on 2026-07-28,
authorized namespace addresses and protected resource metadata. Hosts register
their own tools through `McpTool` and the server builder.

## Usage

Enable the same database feature as core. `state(&Parts)` reads Core's
library state and file streams, the database, the bases, the released
surfaces and the host's tools, builds the tool registry and the transport,
and reports missing state, an invalid public URL, or a host tool whose name
is a duplicate or has no prefix. Mount `transport_routes()` under the MCP
base, `slug_routes()` beside it, and `metadata_routes()` under
`/.well-known/oauth-protected-resource` plus the MCP base, into a router
whose state supplies `McpState` via `FromRef`. Wrap all three routers and any
path returning `verify_call` refusals with `lorebay_http::apply_problems`, using
`ProblemSettings` (Host name, `ExitCodes::Include`), so `404`/`500`/`503`
refusals render as `application/problem+json` with `exit_code`, and `503`
carries `Retry-After`. `transport_routes()` and `metadata_routes()` serve
`/{namespace}/{id}`; `slug_routes()` serves `/{namespace}` (browser GET
redirects; else 404). `verify_call` checks every call first and takes an agent
token only at its namespace address.
The request card uses `Lorebay` as its display name. Request tools and the
card distinguish the parent request from its children. `propose_knowledge`
returns the child IDs submitted by that call; task calls append to their
open parent. `revise_request` requires both `request_id` and `proposal_id`.
`withdraw_request` takes `request_id` and optional `proposal_id`; only the
asker can withdraw, returning `outcome: done` and the resulting request.
Whole withdrawal repeats unchanged; keyed proposal withdrawal replays.
Replayed calls keep their selected child identity even when more proposals
have joined the parent. When a request is passed on, the asking agent's next
tool response includes an `arrived.items` handoff with its stable assignment
ID, request identity, current waiter and explanatory words. The response
also includes an `Arrived` text part. Repeated responses retain the same
assignment identity; reading a response does not mark a request viewed. Only
handoffs in spaces the asking agent can still read are included.
`list_people` reads namespace people with name search, role and person-ID
filters, former people, name or role ordering, cursor paging and totals.
It returns live sponsored-agent counts and RFC 3339 join and departure
times, and never searches by email address. An org admin's agent also gets each
person's `space_role_cap`, `reach` and `takes_ownerless`. Any other agent gets
`space_role_cap` alone, and only when it names, in `space_id`, a space it has
joined where its person may add people.
`list_spaces` and `get_space` read spaces the agent has joined with an active
sponsor membership; `space_id` is optional with one space. `list_spaces` takes
`q`, `view`, and `visibility`. Both return `caller_person` (the name) and
`caller_person_id` (the UUID). Leave `to` out on `ask_question` and
`ask_approval` to ask that person. Without a named task, proposal, entry or
goal, multiple active or waiting spaces need `space_id`. Personal context
and `list_goals` have separate space rules. With `view: "relayed"`,
`list_requests` can omit `space_id` to cover admitted spaces and use `agent`
to filter by the relaying agent's ID. With `operation`, `ask_approval`
infers a sole space for in-space changes and needs `space_id` with multiple;
`disconnect_agent`, `disconnect_sign_in`, `add_person`, `remove_person` and
`change_person` take none. Removing or changing a person takes `person`; a
change also takes `name`, `role` (`admin` or `member`), or both. Targets are
stored by ID; the person's browser approval makes the change. A Question with
`task_id` and `wait: true`, or an Approval with `task_id`, holds its holder's
task Waiting. Reads list `waiting_requests`; resolving its last blocking
request resumes it. `change_task` cannot set or clear Waiting; `goal_id`
files, moves or unfiles its goal. `finish_task` and `cancel_task` end a task.
Knowledge proposals take no `wait` and leave task state alone.

`list_members` groups people by name with their agents and pending state. It
accepts `space_id`, `role`, `kind`, `q`, `former`, `limit` and `cursor`, and
returns whole-space active member counts on every page. The counts and `role`
filter use the role a person's `space_role_cap` allows. Times are RFC 3339.

On protocol versions with an initialization handshake, `initialize.instructions` introduces Lorebay and
its rules on requests, decisions, writes and Personal context. On 2026-07-28, each successful
`get_session_start` result opens with the same introduction as its first text content block.
An answer to a call that names no `session_id` leaves out `binding.session`, inside `session_start` too, and keeps `binding.connection`.

`get_personal_context`, `set_personal_context` and `propose_personal_context`
read, directly save or propose private Personal context per person and space,
using route-only idempotency (storing no submitted text) and returning
`Cache-Control: private, no-store`.

`link_file` records or updates an external `http`/`https` link on a held
working or waiting task. `list_files` pages a space's library (grouped by
task) or one task's files (`requested` first, then `supporting`, then links).
`get_file` returns a completed version's extracted text (hidden runs omitted
and counted, cut past `files.advanced.scanned_text`) for text, PDF, and
scanned Office files, metadata and `download` for other files, or link info.
`start_task` starts and holds a parentless Working task (offering active goals in
`goals_to_file_under` when unfiled, with `more_goals: true` when capped);
`create_task` plans a child under a held `parent`. `change_task` renames held
Working/Waiting tasks, files/moves/unfiles via `goal_id` or `unfiled` (refusing
inactive targets with `task.goal_not_in_force` and inactive sources with
`task.state_invalid`), and replaces draft results (`result.verified`, refusing
Planned with `task.state_invalid`). `finish_task` ends as `done` (optional
`review`/`reviewer`) or `failed`; `cancel_task` records an agent cancellation.
Writes return the task with `outcome: done` and `task_title`. `verify_task`
checks a Verified item; `review_task` asks for review on Done (no `reviewer`
rotates outside leads). Open-note `passage` takes `file` and `quote`, resolving
omitted `version`/`lines`. `accept_task`, `return_task` and `decline_task`
relay verdicts (exact `quote`), `list_tasks` exposes `returned`, and
`claim_task` reclaims a returned task for its sponsor (or for any sponsor who
can write in the space once the original sponsor can't) or takes over a lapsed
Working task (`take_over: true`). `offer_task` takes `task_id`, `to` (active
Contributor+) and optional single-line `note`; puts down the task and opens a
Question. `moon run libs/rust/mcp:{format,lint,build}`; `root:request-card` checks HTML.
