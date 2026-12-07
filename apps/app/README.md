# @lorebay/app

The web host of the self-hosted server: it wires `@lorebay/web` with its
host object and serves the shared pages beside `lorebayd`.

## Usage

Copy `.env.example` to `.env.local` and fill in the values. Then run from the
repository root:

```bash
moon run apps/app:dev
moon run apps/app:format apps/app:lint apps/app:typecheck
moon run apps/app:build
```

`dev` serves the pages on `http://localhost:3000`. `build` writes the
standalone server to `.next/standalone`; it reads its configuration from the
environment when it starts.

## Configuration

The app reads the shared web's variables, listed in the
[web package's README](../../libs/ts/web/README.md#configuration).
