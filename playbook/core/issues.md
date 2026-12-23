# Issues

How work is filed, labeled and planned in Lorebay's repos. Applies to every
issue.

## Where an issue lives

- An issue lives in the repo whose code or docs it changes. Every Lorebay
  repo's issues share one board.
- Work that spans repos gets one issue per repo, as sub-issues of one parent,
  ordered with blocked-by.
- A public issue states the full behavior it asks for and links only public
  pages. A bug in public code is filed in the public repo and reproduced with
  public code alone. A security gap follows `SECURITY.md`; an issue that
  touches one states only the behavior wanted, never how to use the gap.

## What carries what

| Carrier | Carries |
| --- | --- |
| Repo | Where the code or docs change |
| Type | Bug: built behavior differs from its design. Feature: new behavior. Task: no behavior change, such as a refactor, docs, CI or a decision |
| `area:` labels | The product areas it builds |
| Milestone | The release it ships in, one of the repo's milestones. Each milestone's description on GitHub says what it holds |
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
3. An issue takes one `area:` label for each product area it builds: the
   area of each product doc it implements or changes, or `platform` when no
   product doc covers it.
4. Sub-issues take their parent's milestone. The milestone comes from the
   parent issue or from whoever asks for the work. Never infer it from a
   doc. Milestones and blocked-by set the order; the board has no priority.
   Block an issue only on what it can't start without.
5. Status is the only board field: `Todo` when filed, `In Progress` when
   started, with the issue assigned, and `Done` on close, set by the board.
   Before starting an issue, read its asks, acceptance criteria and
   dependencies. Never start one that is assigned to someone else.
6. A question waiting on a decision is a Task, assigned to the decider, that
   blocks the work.
7. A maintainer triages each outside issue: confirms its type, adds areas
   and a milestone, or closes it as not planned or duplicate with a reply.
   An issue with no milestone is untriaged.
8. The body holds the current asks: change the body, never add a comment that
   changes it. An issue In Progress keeps its asks; a change to them is a new
   issue, blocked by it.
9. Use only the labels above and any a repo's root `AGENTS.md` adds. Pull
   requests take none; Dependabot's labels mark its pull requests only.

## Commands

```bash
gh issue create -R lorebayai/<repo> --type Feature \
  --label "area: goals" --label "area: tasks" --milestone "$milestone" \
  --project <board> --title "<outcome>" --body-file <file> \
  [--parent <issue-url>] [--blocked-by <issue-url>,<issue-url>]
gh issue edit <issue-url> --add-assignee @me
gh project item-edit <board> --owner lorebayai --url <issue-url> \
  --field Status --value "In Progress"
```
