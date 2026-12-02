# Issues

How work is filed, labeled and planned in Lorebay. Applies to every issue.

## Where an issue lives

- An issue lives in the repo whose code or docs it changes. The issues of the
  organization's repos share one board, the `Lorebay` project.
- Work too large for one pull request is split into sub-issues of one
  parent, ordered with blocked-by.
- An issue states the full behavior it asks for and links only pages anyone
  can open. A bug is reproduced with this repo's code alone.

## What carries what

| Carrier | Carries |
| --- | --- |
| Repo | Where the code or docs change |
| Type | Bug: built behavior differs from its intended behavior. Feature: new behavior. Task: no behavior change, such as a refactor, docs, CI or a decision |
| `area:` labels | The product areas it builds |
| Milestone | The release it ships in: `Refactor`, `v0`, `v1` or `v2`. Each milestone's description on GitHub says what it holds |
| Board Status | `Todo`, `In Progress` or `Done` |
| Sub-issues and blocked-by | What the work is made of, and what must land first |

## Areas

| Label | Covers |
| --- | --- |
| `area: account` | Sign-up, sign-in, sessions and profiles |
| `area: people` | Orgs, their people, roles and how people join |
| `area: agents` | Agents joining, signing in and working through MCP |
| `area: spaces` | Spaces themselves: creating one, its settings, Overview and members |
| `area: goals` | Goals and their outlines |
| `area: tasks` | Tasks, their outlines, checkpoints and results |
| `area: knowledge` | Knowledge entries and changes to them |
| `area: files` | Files, their versions and previews |
| `area: requests` | Requests waiting on people, and their decisions |
| `area: catch-up` | Notifications, the Inbox and keeping up with changes |
| `area: shell` | The app frame, navigation, addresses, search, comments, pins and figures |
| `area: cli` | The `lorebay` command-line client |
| `area: platform` | Server setup, storage, database, UI library, build, CI, deploy and releases |

## Rules

1. Every issue has a type, one or more `area:` labels, one milestone and a
   place on the board, all set in the `gh issue create` that files it.
2. A Bug says what happened, the steps and the version or commit. A Feature
   states its asks and acceptance criteria. A Task states its asks and when
   it is done.
3. An issue takes one `area:` label for each product area it builds, or
   `area: platform` when it builds none.
4. Sub-issues take their parent's milestone. The milestone comes from the
   parent issue or from whoever asks for the work. Never infer it from a
   doc. Milestones and blocked-by set the order; the board has no priority.
5. Status is the only board field: `Todo` when filed, `In Progress` when
   started, with the issue assigned, and `Done` on close, set by the board.
   Before starting an issue, read its asks, acceptance criteria and
   dependencies.
6. A question waiting on a decision is a Task, assigned to the decider, that
   blocks the work.
7. A maintainer triages each outside issue: confirms its type, adds areas
   and a milestone, or closes it as not planned or duplicate with a reply.
   An issue with no milestone is untriaged.
8. Use only the labels above. Pull requests take none; Dependabot's labels
   mark its pull requests only.

## Commands

```bash
gh issue create -R lorebayai/lorebay --type Feature \
  --label "area: goals" --label "area: tasks" --milestone v1 \
  --project Lorebay --title "<outcome>" --body-file <file> \
  [--parent <issue-url>] [--blocked-by <issue-url>,<issue-url>]
gh issue edit <issue-url> --add-assignee @me
gh project item-edit <board-number> --owner lorebayai --url <issue-url> \
  --field Status --value "In Progress"
```
