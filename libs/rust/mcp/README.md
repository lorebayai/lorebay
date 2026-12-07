# lorebay-mcp

MCP tools, the request card resource, the authorization challenge and
protected resource metadata for the library, and `McpTool`, a host's own
tool registered through the server builder.

## Usage

Enable the same database feature as core. `state(&Parts)` reads Core's
library state, the released surfaces and the host's tools, builds the tool
registry and the transport, and reports missing state, an invalid public URL,
or a host tool whose name is a duplicate or has no prefix. Merge `routes()`
into a router whose state supplies `McpState` through `FromRef`. It serves
`/mcp` and its protected resource metadata, with `Lorebay` as the request
card's display name. To gate the two separately, mount `transport_routes()`
for MCP and `metadata_routes()` for OAuth metadata.

Run `moon run libs/rust/mcp:format libs/rust/mcp:lint libs/rust/mcp:build` from
the workspace root. [`@lorebay/mcp`](../../ts/mcp/README.md) checks the
request card's HTML.
