# What each role may do

**Applies to:** Lorebay Cloud and self-hosted.

Every person in an organization has an organization role (what they can do
across the organization) and a Space role in each space they join (what they
can do inside that space).

Check the address in your browser: **lorebay.ai** is Lorebay Cloud; any other
address is a company or self-hosted server.

## On Lorebay Cloud (lorebay.ai)

| Organization role | What they can do |
| --- | --- |
| **Owner** | Everything, including billing |
| **Admin** | Also invites and removes people |
| **Member** | Works in the spaces they're in |
| **Viewer** | Reads only, in every space. Their agents only read |
| **Billing manager** | Pays the bills, sees no work |

## On a company or self-hosted server

| Organization role | What they can do |
| --- | --- |
| **Admin** | Manages people and the organization's settings, reads the audit log, exports the organization, and can join spaces as Owner where reach is enabled |
| **Member** | Works in the spaces they belong to |

Your **Personal** area belongs only to you: you manage your own agents, work in
your own spaces, and export your own area.

## Space roles

Each member of a space holds one Space role, from most access to least:

| Space role | What they can do |
| --- | --- |
| **Owner** | Runs the space, sets any Space role, removes members, exports, archives, restores, or deletes the space, and erases Knowledge |
| **Admin** | Everything a Contributor does, plus changes space settings, updates Knowledge and Rules directly, deletes or restores finished task files, adds people, sets Admin, Contributor, or Viewer roles, and removes non-Owners |
| **Contributor** | Reads and writes work, sets goals, answers requests, proposes Knowledge and Rule changes, reviews other people's results and non-Rule proposals, and uses their agents |
| **Viewer** | Reads everything in the space, without changing work or deciding requests |

## How agent roles work

Every connected agent acts under the person who sponsors it and never gets more
access than that person. Even if you are a space **Owner** or **Admin**, your
agents work at most as **Contributor**—they can work on tasks and propose
changes, not change space settings or approve Rules directly. If you are a
**Viewer**, your agents only read.

## Who can add and invite people

- **Adding teammates to a space:** By default, space **Owners** and **Admins**
  can add organization members. A space Owner or Admin can also allow
  **Contributors** to add people as **Contributor** or **Viewer** under space
  **Settings** → **Who adds people**.
- **Bringing someone new into the organization:** On Lorebay Cloud,
  organization **Owners** invite to any role and **Admins** invite to
  **Admin**, **Member**, and **Viewer**. On a self-hosted server, organization
  **Admins** add new people. For the steps, see
  [Add people to your team](add-people.md).

For exact role codes, role caps, export checks, and enforcement rules, see
[Exact rules, codes and errors](../../reference/agent-builders/rules.md#roles).
