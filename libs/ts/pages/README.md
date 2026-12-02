# @lorebay/pages

Plain TypeScript web pages built into static files that the lorebayd
executable embeds and serves.

## Usage

Run from the repository root:

```bash
moon run libs/ts/pages:format libs/ts/pages:lint libs/ts/pages:typecheck libs/ts/pages:build
moon run services/daemon:build
```

`libs/ts/pages:build` compiles the page script with TypeScript and copies its HTML
into `libs/ts/pages/out/`. The output is ignored by git. The server build and test
tasks build these files first.

## Docs

Start at the [docs overview](../../../docs/overview.md).
