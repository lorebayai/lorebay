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
base, and `metadata_routes()` under `/.well-known/oauth-protected-resource`
plus the MCP base's path, into a router whose state supplies `McpState`
through `FromRef`. Wrap both routers and any path returning `verify_call`
refusals with `lorebay_http::apply_problems`, using `ProblemSettings` with
the Host name and `ExitCodes::Include`, so `404`, `500`, and `503` refusals
render as `application/problem+json` with `exit_code`, and a `503` also
carries `Retry-After: 1`.
Each router serves `/{namespace}`. `verify_call` is the check every call
passes first: it takes an agent's token only at its own namespace's address.
The request card uses `Lorebay` as its display name. Request tools and the
card distinguish the parent request from its children. `create_request`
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

Run `moon run libs/rust/mcp:format libs/rust/mcp:lint libs/rust/mcp:build`
from the workspace root. `moon run root:request-card` checks the request
card's HTML.
