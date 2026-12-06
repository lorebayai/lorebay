# lorebay-mcp

MCP tools, the request card resource, the authorization challenge and
protected resource metadata for the library, and `McpTool`, a host's own
tool registered through the server builder.

## Usage

Enable the same database feature as core. `state(&Parts)` reads Core's
library state and builds the transport, reporting missing state or an
invalid public URL. Merge `routes()` into a router whose state supplies
`McpState` through `FromRef`. It serves `/mcp` and its protected resource
metadata, with `Lorebay` as the request card's display name. To gate the two
separately, mount `transport_routes()` for MCP and `metadata_routes()` for
OAuth metadata.

Run `moon run libs/rust/mcp:format libs/rust/mcp:lint libs/rust/mcp:build` from
the workspace root. [`@lorebay/mcp`](../../ts/mcp/README.md) checks the
request card's HTML.
