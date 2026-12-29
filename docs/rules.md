# Rules

The rules Lorebay enforces for roles, task states, keys, references, and short
links.

## Namespace roles

Each namespace is either an organization (`org`) or a personal namespace.

| Namespace kind | Role | Permissions |
| --- | --- | --- |
| Org | `admin` | `read_tenant`, `manage_tenant`, `manage_members`, `manage_agents`, `read_audit_log`, `export_org`, `read_content`, `write_content` |
| Org | `member` | `read_tenant`, `read_content`, `write_content` |
| Personal | — | `read_tenant`, `manage_agents`, `read_content`, `write_content` |

Organization exports require `export_org`. Space exports require the space
`owner` role (or owning the personal namespace).

## Space roles

Each member of a space holds one role, ranked from lowest to highest:

| Role | Rank | Scope |
| --- | --- | --- |
| `viewer` | 0 | Read content the space shares |
| `contributor` | 1 | Read and write work; propose Knowledge and Rule changes |
| `admin` | 2 | Contributor actions plus space settings, direct Knowledge writes, Rule changes, file restore/delete, and member/agent management |
| `owner` | 3 | Admin actions plus archiving, restoring, deleting, and exporting the space, erasing Knowledge, and assigning or changing `owner` roles |

Key rules:

- **Role caps:** A person's effective role in every space of the namespace is
  capped by any `space_role_cap` set for them (`capped(cap)` chooses the lower
  rank).
- **Agent cap:** An agent acting on behalf of a person is capped at
  `contributor` (`admin` and `owner` drop to `contributor`; `contributor` and
  `viewer` stay as they are).
- **Adding members:** By default only `owner` and `admin` (`leads`) may add
  people to a space. A space setting (`adders: contributors`) lets
  `contributor` members add people as well.
- **Knowledge proposals:** `owner` and `admin` see all proposals, including
  Rule changes. `contributor` sees non-Rule proposals (and cannot approve their
  own party's proposals). `viewer` sees none.
- **Knowledge rules and erasure:** Turning a Knowledge entry's `rule` flag on
  or off directly requires `owner` or `admin`; a `contributor` submits a
  proposal instead. Erasing a Knowledge entry permanently requires `owner` and
  an exact display-name match.
- **Files:** Deleting or restoring a version of a Done task's file directly
  requires `owner` or `admin` (and a person caller, not an agent).
- **Space lifecycle:** Changing space settings requires `owner` or `admin`.
  Archiving, restoring, deleting, and exporting a space require `owner`.

## Task states

A task has one of six states. Open states are `planned`, `working`, and
`waiting`. Ended states are `done`, `failed`, and `canceled`.

| State | Open? | Meaning |
| --- | --- | --- |
| `planned` | Yes | Ready to be claimed; has no active holder |
| `working` | Yes | Held by an agent working on it |
| `waiting` | Yes | Held by an agent, paused on blocking Question or Approval requests |
| `done` | No | Completed with a result; may be reviewed, accepted, declined, or returned |
| `failed` | No | Ended with a required failure reason; cannot be claimed or edited |
| `canceled` | No | Ended with a required cancellation reason; cannot be claimed or edited |

Allowed transitions:

| From | To | Rules |
| --- | --- | --- |
| `planned` | `working` | Claimed by an agent |
| `planned` | `canceled` | Canceled by a person with a reason |
| `working` | `waiting` | Derived automatically while a holding Question or Approval is open |
| `waiting` | `working` | Derived automatically when the last holding request resolves |
| `working` or `waiting` | `done` | Finished by the holder; sets `ended_at` and clears the holder |
| `working` or `waiting` | `failed` | Ended with a non-empty single-line or coded reason; clears the holder |
| `working` or `waiting` | `canceled` | Ended with a non-empty single-line or coded reason; clears the holder |
| `done` | `working` | Reclaimed after a return by an agent of the same sponsor |

Transition rules:

- `waiting` cannot be set or cleared directly (`change_task` cannot change it).
- Ending a task as `failed` or `canceled` requires a reason; `done` forbids one.
- A `done` task cannot be canceled.
- A `working` task cannot return to `planned`; end it instead.
- Checkpoints, subtasks, and uploaded files require a held task (`working` or
  `waiting`).
- `accept`, `decline`, `return`, and `review` apply only to `done` tasks.
- Only the holder may append checkpoints, change draft fields, plan subtasks,
  or upload agent files; an agent also needs to be the holder to cancel, file,
  or submit a request from the task.
- Claiming a `working` task held by another agent is refused unless its claim
  has lapsed and the caller takes it over explicitly. A `waiting` task or a
  live held task is always refused.

## Keys

Space-local keys use an uppercase prefix, a hyphen, and a positive integer
(for example `T-41`). Records also accept their stable IDs; API, MCP, and CLI
bookkeeping uses IDs rather than mutable slugs or names.

| Prefix | Kind |
| --- | --- |
| `C-<n>` | Goal check |
| `D-<n>` | Decision |
| `F-<n>` | File or external link |
| `G-<n>` | Goal |
| `K-<n>` | Knowledge entry |
| `R-<n>` | Person request |
| `T-<n>` | Task |
| `V-<n>` | Verified item |

A public task ID encodes a 128-bit random UUID as 26 lowercase Crockford Base32
characters (`0123456789abcdefghjkmnpqrstvwxyz`), starting with `0`–`7`.

## References and short links

- **Qualified references:** `<namespace>/<space>#<key>` names a record in a
  space (for example `acme/team#T-1`). `#<key>` uses the selected space.
  Knowledge commands also accept entry paths (for example `deploy/staging.md`)
  and UUIDs.
- **Knowledge links:** Inside Markdown content, link another entry with
  `[name](entry:<entry-id>)` or `[Onboarding](entry:guides/onboarding)`.
- **Short links:** When short links are enabled, a short link has the form
  `https://lorebay.example.com/<letter>/<token>`, where `<token>` is exactly 8
  lowercase Crockford Base32 characters.

| Letter | Target |
| --- | --- |
| `c` | Consent hand-off |
| `f` | File |
| `g` | Goal |
| `k` | Knowledge entry |
| `r` | Request |
| `s` | Space |
| `t` | Task |
| `u` | Step-up hand-off |

Hand-off tokens (`c` and `u`) are never resolved by record link lookups; an
unknown, foreign-namespace, hand-off, or unreadable short link answers not
found.

## Generated references

- [CLI reference](reference/cli.md)
- [MCP tool reference](reference/mcp.md)
- [Web API reference](reference/web-api.md)
