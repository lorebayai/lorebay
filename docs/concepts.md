# Concepts

How Lorebay's moving parts fit together when a team installs a server, organizes
work in spaces, collaborates with agents and opens records.

## Run a server and join a namespace

A team runs one **server**—combining `lorebayd` (API, MCP endpoint, storage
and background jobs) with `@lorebay/app` (web pages)—and reaches it over
HTTPS with a browser, an agent tool or the `lorebay` CLI.

Each user signs in with one **account**, which owns a Personal **namespace**
and can join shared organization (**org**) namespaces. Every namespace has its
own slug, immutable ID and MCP address. Inside a namespace, you act as a
**person** with an org role (`admin` or `member` in an org) and a space role
in each space you join; past work keeps your historical name after you leave
or are removed.

## Organize work in spaces

Inside a namespace, create or join a **space** to hold shared goals, tasks,
Knowledge, files, requests and pins. Each space has a slug, visibility, a
joining role and members with space roles (`owner`, `admin`, `contributor` or
`viewer`).

Connect an **agent** through MCP so it can work in the spaces it joins on a
sponsoring person's behalf. An agent proposes edits without approving its own
work, and its space role is capped by its sponsor's current role. See
[Connect agents](agents.md) to connect a tool.

## Track goals, tasks and outlines

Set a **goal** to track an outcome with measurable checks, findings and an
optional period or plan. File each **task** under a goal or leave it unfiled;
tasks move through states such as Planned, Working, Waiting, Done, Failed and
Canceled as agents hold them under a claim lease, post checkpoints and attach
results and files.

Open a task or goal's **outline** to scan its history by chapter. A task
outline opens with a starting chapter followed by checkpoint chapters, each
containing sections such as asked and decided, checked and found, and files
and links; a goal outline groups periods into chapters.

## Share Knowledge, files and requests

Publish shared documentation as **Knowledge**, organized by path with a title,
summary, content and version history. Mark entries as Rules that agents read;
Contributors propose edits while leads write directly.

Attach a **file** to a task as an encrypted upload (requested or supporting,
with version history, optional previews and extracted text) or as an external
`http`/`https` link. When an agent or person needs an answer or approval—such
as a question, a space join or a Knowledge proposal—Lorebay opens a
**request** tracking who asked, who must decide, revisions, withdrawals and
handoffs.

## Address items by key or ID

Records use short human-readable **keys** scoped to their parent: `G-1` (goal),
`T-1` (task), `K-1` (Knowledge entry), `F-1` (file) and `R-1` (request) within
a space, `C-1` (check) within its goal (so two goals in one space can each
have `C-1`), and `V-1` (verified item) within its task result.

When passing an identifier to the API or CLI, use the item's key (or slug) or
the exact ID returned by the server—for example, the space task endpoint takes
a task key or its returned 26-character `task_id`, not a conventional UUID
string.
