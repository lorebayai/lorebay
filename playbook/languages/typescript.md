# TypeScript

## Packages and dependencies

- Project placement, naming and boundaries must follow the layout and
  dependency rules the repo's contributor docs give.
- A package must be named `@lorebay/<folder>`, and its `package.json` must
  set `"type": "module"`, and `"private": true` unless the package is
  published to npm.
- Every third-party dependency version must be declared once, as an exact
  version, in the `catalog` of `pnpm-workspace.yaml`. Packages must reference
  it with `"catalog:"` and must not declare a version; workspace packages
  depend on each other with `"workspace:*"`.
- Before adding a dependency, its author must run
  `npm view <package> dist-tags.latest` from outside the repo and use that
  release. An older pin may be used only when the latest cannot work, with a
  one-line comment above its catalog entry naming the cause.
- pnpm's `minimumReleaseAge` must keep its default. A branch may list a
  release under a day old in `minimumReleaseAgeExclude` as an exact
  `<name>@<version>`; `main` must have no `minimumReleaseAgeExclude`.
- After changing dependencies, its author must run `pnpm install` from the
  repo root and commit `pnpm-lock.yaml` with the change.

## Checks and lint policy

- Each project's `tsconfig.json` must extend the root `tsconfig.base.json`,
  which sets `strict` and `noUncheckedIndexedAccess`; a project must not turn
  either off.
- Each project's `eslint.config.js` must include `typescriptConfig` from the
  root `eslint.base.js`; Prettier uses the root `.prettierrc.json`. A project's
  own configs add only what that project needs.
- Authors must run Prettier and ESLint on the changed files, Stylelint where
  the package has it, and `moon run <project>:typecheck`, following
  [contribution.md](../core/contribution.md#ci).
- What a page saves in the browser must be kept by ID, as
  [rust.md](rust.md#ids-and-names) sets.
- moon infers a project's direct `workspace:*` packages from its
  `package.json`. A project's `moon.yml` must list in `dependsOn`, by package
  name, each one it reaches only through another or names in a project
  input. The shared `format`, `lint` and `typecheck` tasks in
  `.moon/tasks/typescript.yml` take every dependency's `src/**/*`,
  `messages/**/*` and `package.json` through `{ project: "^", filter: [...] }`;
  `lint` also takes `eslint.interface-text.js`. In a project with
  dependencies, a task its `moon.yml` defines with `@group(typescript)` adds
  the same input. moon picks the tasks a change affects by their inputs, so
  a missing dependency lets a change to it skip the project's checks.
- Every `moon.yml` must name other projects by package or crate name, never
  by path, in `dependsOn`, task deps and project inputs. A `moon.yml` under
  `libs/` or `tests/e2e/` must also name no file by a workspace-root path
  (`/...`) and run no task from the workspace root, so a host's moon
  workspace can list the project from a vendored copy. Root files every
  project shares stay in `.moon/tasks/`.
- Formatting fixes should use `pnpm --filter <package> exec prettier --write .`;
  automatic lint fixes should use `pnpm --filter <package> exec eslint --fix .`.
  Authors must review automatic fixes and rerun the checks.
- Code must pass lint with no warnings. A justified exception must use
  `// eslint-disable-next-line <rule> -- <reason>` on the narrowest line,
  never a file-wide or block-wide disable.
- Prettier formats every file in a project except Markdown, which keeps the
  repo's style from [documentation.md](../core/documentation.md).
- Comments must follow [code-comments.md](../core/code-comments.md).

## Server code and configuration

- Server-only modules must live under `src/server/` and start with
  `import "server-only";`, so importing one from a Client Component fails the
  build.
- Only `src/server/config.ts` reads `process.env`; `src/instrumentation.ts`
  may read `NEXT_RUNTIME`. `config.ts` parses the environment with a zod
  schema and returns a frozen object from `getConfig()`, and
  `instrumentation.ts` loads it at server start.
- `next build` must succeed with no environment variables: configuration is
  read at server start and at request time, so an image holds no secret.
- Environment variables must follow lorebay-config's
  `<PREFIX>__<SECTION>__<FIELD>` form with the app's prefix: `WEB` for a
  web host, which the shared web's config reads, and otherwise the one its
  folder name gives. They must not start with `NEXT_PUBLIC_`, which
  Next.js inlines into browser bundles.
- A limit, timeout or lifetime a change adds must be a setting with a default
  in `config.ts`, with [the same exceptions](rust.md#numbers-are-settings).
- A configuration error must name each invalid variable and must not print
  its value.
- Secrets and access tokens must not reach a Client Component, a prop or a
  Server Action result.

## Next.js

- Before using a Next.js API, authors must read its guide in the project's
  `node_modules/next/dist/docs/`, which matches the installed release.
- `next.config.ts` must set `agentRules: false`, so `next dev` does not edit
  `AGENTS.md`.
- `next dev` and `next build` must leave the git tree unchanged; files they
  generate, such as `next-env.d.ts`, stay gitignored.
