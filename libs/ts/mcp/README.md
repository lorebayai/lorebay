# @lorebay/mcp

The checks of the request card that `lorebay-mcp` serves, in
`libs/rust/mcp/src/request-card.html`.

## Usage

Run `moon run libs/ts/mcp:card` from the workspace root. The check uses the
shared Prettier settings and extracts the HTML's inline module into a
temporary directory for strict TypeScript and ESLint checks.
