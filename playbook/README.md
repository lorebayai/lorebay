# Playbook

Conventions for coding agents working in this repo. Each file is a fragment
that an `AGENTS.md` imports, so an agent loads only the rules for the folder
it works in.

## Usage

Import a fragment from an `AGENTS.md`, with the path written relative to that
`AGENTS.md`:

```markdown
Follow these playbook fragments:

- @playbook/core/documentation.md
```

From `services/daemon/AGENTS.md`, the same import is
`@../../playbook/core/documentation.md`. The full rules for `AGENTS.md` files
are in [documentation.md](core/documentation.md#agent-instructions).

| Folder | Holds | Imported by |
| --- | --- | --- |
| `core/` | Rules for every change in the repo | The root `AGENTS.md` |
| `languages/` | Rules for one language | The `AGENTS.md` of projects in that language, or of a folder above several of them |
| `topics/` | Rules for one kind of work | The `AGENTS.md` of folders where that work happens |

Fragments:

- [core/code-comments.md](core/code-comments.md): when code gets a comment,
  and how it reads.
- [core/contribution.md](core/contribution.md): worktrees, pull requests,
  CI, reviews, landing, cleanup and releases.
- [core/documentation.md](core/documentation.md): where docs live, READMEs,
  `AGENTS.md` files.
- [core/issues.md](core/issues.md): where an issue lives, its type, areas,
  milestone and board Status.
- [languages/rust.md](languages/rust.md): Rust crates, layers,
  dependencies, lints and code rules.
- [languages/typescript.md](languages/typescript.md): TypeScript packages,
  the pnpm catalog, checks, the embedded pages and Next.js.
- [topics/brand.md](topics/brand.md): applying the design tokens and fonts
  in web host and UI library code.
- [topics/design-docs.md](topics/design-docs.md): placing, shaping,
  writing and reviewing design docs, in `docs/` and `lib/docs/`.
- [topics/github-actions.md](topics/github-actions.md): writing and pinning
  GitHub Actions workflows.
- [topics/rust-http.md](topics/rust-http.md): serving the Web API from a
  Rust service: layout, requests and responses, handlers and problems.
- [topics/rust-services.md](topics/rust-services.md): a Rust service's
  crate layout, layers, errors, configuration, startup and container image.
- [topics/seaorm.md](topics/seaorm.md): storing data through SeaORM, on
  SQLite and, where it differs, on Postgres: migrations, generated entities,
  repositories, queries and transactions.
- [topics/testing.md](topics/testing.md): integration, E2E, deployment, skill
  acceptance and unit tests, and milestone acceptance.

## Invariants

- A fragment never `@`-imports another file. Imports happen only in
  `AGENTS.md` files, so what an agent loads is visible in one place. Refer to
  another fragment with a normal Markdown link.
- A fragment holds rules shared by more than one folder, or rules for one
  kind of work. A rule for one folder goes in that folder's `AGENTS.md`.
- Everything imported loads in full into the agent's context. A `core/`
  fragment loads in every session and must stay within 150 lines; any other
  fragment within 300.
- Fragments state rules, in the present tense, using must, must not, should
  and may. They hold no history.
- Adding, renaming or deleting a fragment updates the list above and every
  `AGENTS.md` that imports it, in the same change.
- Fragments are public text: they name no private repo and link only pages
  anyone can open.
