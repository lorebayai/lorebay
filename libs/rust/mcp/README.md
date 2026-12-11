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
through `FromRef`. Each serves `/{namespace}`. `verify_call` is the check
every call passes first: it takes an agent's token only at its own
namespace's address. The request card uses `Lorebay` as its display name.

Run `moon run libs/rust/mcp:format libs/rust/mcp:lint libs/rust/mcp:build` from
the workspace root. [`@lorebay/mcp`](../../ts/mcp/README.md) checks the
request card's HTML.
