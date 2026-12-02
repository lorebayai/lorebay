# Documentation

Where each kind of document lives and what belongs in it. Applies to every
change in the repo.

## Homes

| Document | Lives in | Holds |
| --- | --- | --- |
| `README.md` | The repo root and every project folder | Orientation: what it is, how to use it |
| `AGENTS.md`, with a `CLAUDE.md` symlink | The repo root and folders with their own agent rules | Rules for agents working in that folder |
| Manuals | `docs/`, indexed by its `README.md` | How people install, run, administer, use and extend Lorebay |
| `CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md` | The repo root | How outside contributors propose changes, report vulnerabilities and behave |
| Issue forms and the pull request template | `.github/` | What a new issue or pull request asks for |
| Playbook fragments | `playbook/` | Conventions shared by several folders |
| Drafts, plans, reviews | `docs/superpowers/` and `.superpowers/` (gitignored) | Local working files |

A **project folder** has its own manifest (`Cargo.toml` or `package.json`).
It can be a crate or package under `libs/`, a service under `services/`, an
app under `apps/`, or a test suite under `tests/`.

- Each fact has one home. Link to it instead of copying it.
- Write in American English, using the product's terms exactly.
- Committed docs describe the current state. History lives in git and pull
  requests.
- A change that makes a doc wrong fixes that doc in the same pull request.
- Never commit, or link to, files in `docs/superpowers/` or `.superpowers/`.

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
| `## Docs` | One link to the manual or playbook fragment that covers it | When there is one |

The root README has `# <name>` and one paragraph, `## Getting started`,
`## Repository layout` (one line per top-level folder), `## Docs` and
`## License`.

Other folders with a README, such as `playbook/`, use the project sections
that apply.

### What stays out

| Content | Its home |
| --- | --- |
| Change history: "now supports", "previously", "no longer", dates, versions | Git log, the PR description, `CHANGELOG.md` for released artifacts |
| Issue keys and PR numbers | The PR or issue |
| Design rationale, trade-offs, findings, benchmarks | The issue or the pull request |
| Why a particular line of code exists | A code comment |
| Full API reference | Generated docs: rustdoc, typedoc |
| Debugging notes and troubleshooting history | Nowhere |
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
  symlink to it (`ln -s AGENTS.md CLAUDE.md`), never a separate file, added
  in the same change.
- Add an `AGENTS.md` to a folder only when that folder needs rules or
  fragments its parents don't give. Claude Code loads a nested one when it
  works in that folder.
- An `AGENTS.md` has this shape:

  ```markdown
  Follow these playbook fragments:

  - @../playbook/languages/rust.md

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
