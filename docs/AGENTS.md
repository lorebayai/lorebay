## Docs conventions

- `docs/` holds manuals only: pages for people who use Lorebay Cloud or
  install, run, administer or use a self-hosted Lorebay server. Design notes,
  plans and glossaries have no home here.
- [README.md](README.md) lists every manual page by part and group.
- A manual describes what is released today, in the product's words, and links
  rather than repeats another manual.

## Page template

- Start every page with `# Heading`, followed by one `**Applies to:**` line
  using one of these exact values: `Lorebay Cloud and self-hosted.`,
  `Lorebay Cloud only.`, or `Self-hosted only.`. Add no front matter.
- Use these sections in order:
  1. Opening paragraph(s): when you want this (no heading).
  2. `## What you need`
  3. `## Steps`
  4. `## What you see now`
  5. `## Ask your agent` (where it helps)
  6. `## If it doesn't work`
- When a page that applies to both differs between hosted and self-hosted, keep
  two visible blocks with these exact headings:
  `## On Lorebay Cloud (lorebay.ai)` and
  `## On a company or self-hosted server`.

## Writing rules

- Cover one task per page.
- Write to the reader as "you" and use everyday words ("your AI tool", "agent";
  use no "harness", "MCP" or "namespace" on a task page).
- Write numbered steps with one action each.
- Write screen labels exactly as shown in the app, in **bold**.
- Show web or agent ways first.
- Name no one AI tool first where any supported tool will do.
- Document only what is released today. Do not name prices, tiers, or seats.
- A renamed heading or file gets a redirect.
- Pictures come only from `moon run tests/e2e:docs-shots`, which writes PNGs
  into `docs/images/<part>/`; adding a new picture adds its story to
  `tests/e2e/src/docs-shots/shots.ts`.

## Manual structure

```text
docs/
  README.md  AGENTS.md  CLAUDE.md     for the repo, not part of the manual
  index.md                            start page
  images/<part>/                      pictures
  start/                              Get started
    before-you-begin/  what-lorebay-is, words
    first-hour/        sign-in, invite-an-agent, first-task, troubleshooting
  use/                                Use Lorebay
    work/              spaces, goals, tasks, knowledge, files
    keep-up/           requests, catch-up
    team/              add-people, roles
    account/           profile, notifications, your-data
    organization/      set-up, plan; Lorebay Cloud only
  connect/                            Connect your AI
    tools/             coding-tools, antigravity, chat-apps, cant-connect
    manage/            rename-or-remove, plugin
  server/                             Run your own server
    set-up/            install, https, accounts, storage, settings, security
    keep-running/      update, back-up-and-restore, health-and-errors,
                       server-errors
    internals/         account-commands, data
  reference/                          For developers
    scripts/           cli, web-api
    agent-builders/    mcp, rules, search
    server-owners/     configuration and one page for each setting group,
                       generated from settings.json
```

Each part also has its opening page, `index.md`.

- Three levels at most: a part (in the header), a group (in that part's
  sidebar), and a page.
- Five parts. Each has 2 to 5 groups of at most 7 pages; only the group you are
  in is open. Order follows what a person does first, not the alphabet.
- Names are in the reader's words; two entries a non-engineer can't tell apart
  get merged or renamed.
- Each part has a short opening page that links all its pages by group with one
  line each.
- A new page needs a place in this structure. A group that passes 7 is split or
  merged.

## Page limits

These limits apply to a page that shows how to do something. For developers
pages and pages that only explain are exempt from 1 to 6.

| # | Limit |
| ---: | --- |
| 1 | At most 8 numbered steps, one action each |
| 2 | At most 3 commands to finish the task, 5 on the whole page |
| 3 | A command is one line of at most 100 characters: no `\`, no pipe, no `$( )`, no text typed into a file |
| 4 | The reader fills in at most 2 configuration or CLI placeholder values (required authored-content fields in web forms do not count), makes no secret by hand and edits no file (one, where the task is to change a setting) |
| 5 | At most 80 words before the first action |
| 6 | At most 500 words, "If it doesn't work" not counted, with at most 5 entries there |
| 7 | One way to do it. Another way is one tab or one link |
| 8 | **What you see now** names something visible: words on the screen or one line of output |
| 9 | A warning about data stands before the command |
| 10 | The task ends on its own page, never with "see another page for the commands" |
| 11 | Headings go no deeper than `###`. Commands appear only in Run your own server, For developers and **Do it by hand** |

A task that can't be described within these limits is a fault of the product:
file an issue for a better default, a button or a short command instead of
writing a longer page.
