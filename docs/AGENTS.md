## Docs conventions

- `docs/` holds manuals only: pages for people who use Lorebay Cloud or
  install, run, administer, use or extend a self-hosted Lorebay server. Design
  notes, plans and glossaries have no home here.
- [README.md](README.md) stays the manual index of the pages that exist until
  `docs/index.md` is written: one line per manual, linked once the manual is
  written.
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
- Show web or agent ways first; put commands only on self-hosted and command
  line pages.
- Name no one AI tool first where any supported tool will do.
- Document only what is released today. Do not name prices, tiers, or seats.
- A renamed heading or file gets a redirect.
- Pictures come only from `moon run tests/e2e:docs-shots`, which writes PNGs
  into `docs/images/`; adding a new picture adds its story to
  `tests/e2e/src/docs-shots/shots.ts`.

## Manual structure

```text
Start page (`docs/index.md`): three things most people come for, then one door per part
├─ Get started
│   ├─ Before you begin: What Lorebay is · Words we use
│   └─ Your first hour: Create your account or sign in · Connect your AI and start a space · Give your first task · If something doesn't work
├─ Use Lorebay
│   ├─ Do the work: Make a space · Set a goal · Follow and check tasks · Keep what your team learns · Share files and choose who sees them
│   ├─ Keep up: Answer what waits for you · See what changed
│   ├─ Your team: Add people to your team · What each role may do
│   ├─ Your account: Your profile and sign-in · Choose your emails and alerts · Download or delete your data
│   └─ Your organization (marked Lorebay Cloud): Set up your organization · Your plan
├─ Connect your AI
│   ├─ Pick your tool: Claude Code, Codex and other coding tools · Antigravity · Claude app and other chat apps · My agent can't connect or join
│   └─ Look after your agents: Rename or remove an agent · What the plugin adds
├─ Run your own server
│   ├─ Set it up: Install · Change settings · Set up accounts and sign-in · Make it secure
│   ├─ Keep it running: Update your server · Back up and restore · Check health and fix errors
│   └─ Behind the scenes: Account commands · What is stored where
└─ Reference
    ├─ For scripts: Command line · Web API
    └─ For agent builders: What agents can do · Exact rules, codes and errors
```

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
