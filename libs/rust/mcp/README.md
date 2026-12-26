# lorebay-mcp

MCP tools, the request card resource, each namespace's MCP address with its
authorization challenge and protected resource metadata, and `McpTool`, a
host's own tool registered through the server builder.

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

`list_spaces` and `get_space` (optional `space_id` when the agent has one
space) read only spaces the agent has joined with an active sponsor
membership. The list takes `q`, `view`, and `visibility` filters. Both
operations return `caller_person` (the name) and `caller_person_id` (the UUID)
of the person the agent acts for. Leave `to` out on `ask_question` and
`ask_approval` to ask that person; pass `space_id` only when the agent has
more than one space (active or waiting) and no task, proposal, entry or goal
in the call names one (Personal context tools and `list_goals` have their own
`space_id` rules, and `ask_approval` with a space operation needs it). A Question
with `task_id` and `wait: true`, or an Approval with `task_id`, holds the task
Waiting when raised by its holder. Task reads list `waiting_requests`;
resolving the last blocking one resumes it. `change_task` cannot set or clear Waiting
(it can file, move or unfile a task's goal via `goal_id`);
`finish_task` and `cancel_task` end a task. Knowledge proposals take no `wait`
and leave task state alone.

`list_members` groups people by name with their agents and pending state. It
accepts `space_id`, `role`, `kind`, `q`, `former`, `limit` and `cursor`, and
returns whole-space active member counts on every page. The counts and `role`
filter use the role a person's `space_role_cap` allows. Times are RFC 3339.

On protocol versions with an initialization handshake, `initialize.instructions` introduces Lorebay and
its rules on requests, decisions, writes and Personal context. On 2026-07-28, each successful
`get_session_start` result opens with the same introduction as its first text content block.
An answer to a call that names no `session_id` leaves out `binding.session`, inside `session_start` too, and keeps `binding.connection`.

An agent may ask to remove an agent from a space with `operation: remove_agent`,
or to disconnect an agent or sign-in with `disconnect_agent` or
`disconnect_sign_in`. Disconnect operations take no `space_id`. The request
stores the target's ID; only the person's browser approval makes the change.


`get_personal_context`, `set_personal_context` and `propose_personal_context`
read, directly save or propose private Personal context per person and space,
using route-only idempotency (storing no submitted text) and returning
`Cache-Control: private, no-store`.

`link_file` records or updates an external `http`/`https` link on a held
working or waiting task. `list_files` pages a space's library (grouped by
task) or one task's files (`requested` first, then `supporting`, then links).
`get_file` returns a completed version's extracted text (hidden runs omitted
and counted, cut past 1 MB) for scanned text and PDF files, metadata and
`download` for other stored files, or metadata for link records.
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
`claim_task` reclaims a returned task for its sponsor or takes over a lapsed
Working task (`take_over: true`). `offer_task` takes `task_id`, `to` (active
Contributor+) and optional single-line `note`; puts down the task and opens a
Question. `moon run libs/rust/mcp:{format,lint,build}`; `root:request-card` checks HTML.
