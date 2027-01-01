# Documentation

Where each kind of document lives and what belongs in it. Applies to every
change in the repo.

## Homes

| Document | Lives in | Holds |
| --- | --- | --- |
| `README.md` | The repo root and every project folder | Orientation: what it is, how to use it |
| `AGENTS.md`, with a `CLAUDE.md` symlink | The repo root and folders with their own agent rules | Rules for agents working in that folder |
| `EXTENDING.md` | Beside the library it describes | How developers build on that library |
| Design docs | The repo that plans the product: `docs/` for product- and system-wide designs; `<project>/docs/` for one project's. A repo planned elsewhere keeps manuals, not design docs | The current design |
| Manuals | `docs/` in a repo planned elsewhere, indexed by its `README.md` | How people install, run, administer and use what it ships, and use the hosted service built on it |
| `CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md` | The root of a public repo | How outside contributors propose changes, report vulnerabilities and behave |
| Issue forms and the pull request template | `.github/` | What a new issue or pull request asks for |
| Glossary | `CONTEXT.md` at the root of the repo that plans the product; `<project>/CONTEXT.md` for terms a project owns | Canonical domain terms |
| Design system | `DESIGN.md` beside the UI library | How every Lorebay interface looks, with its design tokens |
| Product context | `PRODUCT.md` at the root of the repo that plans the product, beside a `DESIGN.md` symlink to the design system | What design tools read about Lorebay, each line linking the product doc section that owns it |
| Playbook fragments | `playbook/` | Conventions shared by several folders |
| Drafts, plans, reviews | `docs/superpowers/` and `.superpowers/` (gitignored) | Local working files |

A **project folder** is a folder with its own manifest (`Cargo.toml`,
`package.json` or `pyproject.toml`) under `apps/`, `services/`, `libs/`,
`tests/` or `tools/`.

- Each fact has one home. Link to it instead of copying it.
- Repos keep no changelog file. A release's notes are generated from the
  titles of its pull requests.
- Write in American English.
- Committed docs describe the current state. History lives in git and pull
  requests.
- Docs carry no planning: no release, milestone, priority, date, estimate,
  issue or pull request number or link, roadmap, or note of planned or later
  work. The GitHub Project and its milestones hold them. A design that turns
  on over time names the release gate or capability that turns it on, never
  when.
- A change that makes a doc wrong fixes that doc in the same pull request.
- Never commit, or link to, files in `docs/superpowers/` or `.superpowers/`.
- Design docs follow the design-docs fragment that their folder's
  `AGENTS.md` imports.

## READMEs

A README orients someone arriving at a folder today: what it is, how to use
it, and where to read more.

### Sections

A project README has these sections, in this order, and no others:

| Section | Holds | Required |
| --- | --- | --- |
| `# <name>` and one paragraph | What it is and who uses it | Yes |
| `## Usage` | The commands to build, test and run it | Yes |
| `## Configuration` | A table of env vars and config keys | When it reads config |
| `## Invariants` | Rules contributors must follow that types, tests and lint don't enforce | When there are any |
| `## Docs` | One link to its design home, or to the doc that covers it | When there is one |

The root README has `# <name>` and one paragraph, `## Getting started`,
`## Repository layout` (one line per top-level folder), `## Docs`, and
`## License` in a public repo.

Other folders with a README, such as `playbook/` or `design/`, use the project
sections that apply.

### What stays out

| Content | Its home |
| --- | --- |
| Change history: "now supports", "previously", "no longer", dates, versions | Git log, the PR description and a release's generated notes |
| Issue keys and PR numbers | The PR or issue |
| Design rationale, trade-offs, findings, benchmarks | A design doc in the repo that plans the product, or else the issue or pull request |
| Links to individual design docs | One link to the design home's `overview.md` |
| Why a particular line of code exists | A code comment |
| Full API reference | Generated docs: rustdoc, typedoc, proto comments |
| Debugging notes and troubleshooting history | The repo's runbooks, or nowhere |
| Instructions for agents | `AGENTS.md` |

### Editing

- Edit in place: rewrite the sentence the change made wrong. Never add a note
  about the change.
- Change a README only when what its readers see changes: commands,
  configuration, public behavior, or who uses it. Internal refactors leave it
  alone.
- Keep a line only if someone new needs it to use or change the folder today.
- A README must stay within 100 lines. Past that, move content to its home.
- Read a project's README before changing the project.

## Agent instructions

- `AGENTS.md` is the agent instruction file. The `CLAUDE.md` beside it is a
  symlink to it (`ln -s AGENTS.md CLAUDE.md`), never a separate file.
- Add an `AGENTS.md` to a folder only when that folder needs rules or
  fragments its parents don't give. Claude Code loads a nested one when it
  works in that folder.
- An `AGENTS.md` has this shape:

  ```markdown
  Follow these playbook fragments:

  - @../../playbook/languages/rust.md

  ## <Folder> conventions

  - Rules that apply only to this folder.
  ```

- Write each import path relative to the `AGENTS.md` that holds it, as its own
  list item with nothing after the path.
- Import a fragment at the deepest folder that needs it. A folder may import
  one once for its subfolders when most of them need it; the others then
  load it too. The root imports only `core/` fragments, because everything
  imported loads into every session under that folder.
- Never restate a rule an imported fragment already gives.
- An `AGENTS.md` holds rules, not orientation. To give agents a folder's
  README, import it (`@README.md`) instead of restating it.
