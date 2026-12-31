# @lorebay/docs

The static documentation site that builds the user manual in `docs/` using
Docusaurus and tokens from `@lorebay/ui`.

## Usage

Run from the repository root:

```bash
moon run apps/docs:dev
moon run apps/docs:format apps/docs:lint apps/docs:typecheck
moon run apps/docs:build
```

`dev` serves the site locally at `http://localhost:3000`. `build` writes the
static site to `build/`.
