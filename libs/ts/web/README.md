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
