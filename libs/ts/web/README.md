# @lorebay/web

The shared half of every Lorebay web host: page views, the shell, the route
list, the Web API client, the server half that holds the browser session, and
the modules a host's route files re-export. A host wires it with one `Host`
object, whose type `@lorebay/web` exports.

## Usage

Run from the repository root:

```bash
moon run libs/ts/web:format libs/ts/web:lint libs/ts/web:typecheck
```

The Storybook development server listens on port 6007. The static build writes
to `storybook-static/`.

```bash
moon run libs/ts/web:storybook
moon run libs/ts/web:build-storybook
```

## Configuration

| Variable | Meaning |
| --- | --- |
| `WEB__BASES__WEB` | Public base address for web pages. |
| `WEB__BASES__API` | Public base address for the Web API. |
| `WEB__BASES__MCP` | Public base address for the MCP server. |
| `WEB__BASES__PREVIEWS` | Optional preview base address. Previews use the web base when unset. |
| `WEB__API__URL` | Origin of the Internal listener, with no path, query or credentials. |
| `WEB__PROXY__TRUSTED_HOPS` | Number of entries trusted proxies append to `X-Forwarded-For`. Set `0` to skip address forwarding, or `1` for direct local development. |
| `NEXT_SERVER_ACTIONS_ENCRYPTION_KEY` | Key for Next.js Server Action IDs and closures, shared by every instance. |
