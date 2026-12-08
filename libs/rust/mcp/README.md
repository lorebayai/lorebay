# lorebay-mcp

MCP tools, the request card resource, the authorization challenge and
protected resource metadata for the library, and `McpTool`, a host's own
tool registered through the server builder.

## Usage

Enable the same database feature as core. `state(&Parts)` reads Core's
library state, the released surfaces and the host's tools, builds the tool
registry and the transport, and reports missing state, an invalid public URL,
or a host tool whose name is a duplicate or has no prefix. Mount
`transport_routes()` for `/mcp` and `metadata_routes()` for its OAuth
protected resource metadata into a router whose state supplies `McpState`
through `FromRef`. The request card uses `Lorebay` as its display name.

Run `moon run libs/rust/mcp:format libs/rust/mcp:lint libs/rust/mcp:build` from
the workspace root. [`@lorebay/mcp`](../../ts/mcp/README.md) checks the
request card's HTML.
