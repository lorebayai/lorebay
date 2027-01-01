# Rules

Rules Lorebay enforces for roles, task states, keys, references, and short
links. For an everyday overview of roles, see
[What each role may do](../../use/team/roles.md).

## Roles

### Namespace roles

Each namespace is either an organization (`org`) or a personal namespace.

| Namespace kind | Role | What they may do |
| --- | --- | --- |
| Org | `admin` | Administer the organization and its members and agents, read the audit log, export the whole namespace, and join or raise themselves to space `owner` (`lorebay space join-as-owner`) when reach is enabled |
| Org | `member` | Read and write content in spaces they belong to |
| Personal | — | Manage their own agents, read and write content in their spaces, and export the whole namespace |

Whole-namespace exports (`lorebay export --org`) require org `admin` (or owning
the personal namespace). Space exports (`lorebay export --space`) always
require the effective space `owner` role — personal namespace ownership does
not bypass that check.

### Space roles

Each member of a space holds one role, from lowest to highest:

| Role | Scope |
| --- | --- |
| `viewer` | Read content the space shares |
| `contributor` | Read and write work; propose Knowledge and Rule changes |
| `admin` | Contributor actions plus space settings, direct Knowledge writes, Rule changes, file restore/delete, and member/agent management (cannot assign `owner`) |
| `owner` | Admin actions plus archiving, restoring, deleting, and exporting the space, erasing Knowledge, and assigning or changing `owner` roles |

Key rules:

- **Role caps:** A person's effective role in every space of the namespace is
  capped by any `space_role_cap` set for them. Org admins using
  `lorebay space join-as-owner` are subject to the same cap.
- **Agent cap:** An agent acting for a person is capped at `contributor`
  (`admin` and `owner` drop to `contributor`). If its sponsor is a `viewer`,
  even a `contributor` agent is capped at `viewer`.
- **Adding members:** By default only `owner` and `admin` (`leads`) may add
  people. With `adders: contributors` (`lorebay space change --adders
  contributors`), a `contributor` may add people as `viewer` or `contributor`
  only. `admin` may grant up to `admin`; only `owner` may grant `owner`.
- **Knowledge proposals:** `owner` and `admin` see all proposals, including
  Rule changes. `contributor` sees non-Rule proposals and cannot approve their
  own party's proposals. `viewer` sees none.
- **Knowledge rules and erasure:** Turning a Knowledge entry's `rule` flag on
  or off directly requires `owner` or `admin`; a `contributor` proposes it
  instead. Erasing a Knowledge entry, version, or decided proposal's text
  permanently (`lorebay knowledge erase`) requires `owner` and an exact
  display-name match.
- **Files:** Deleting or restoring a version of a `done` task's file directly
  requires `owner` or `admin` (and a person caller, not an agent).
- **Space lifecycle:** Changing space settings requires `owner` or `admin`.
  Archiving, restoring, deleting, and exporting a space require `owner`.

## Task states

Open states are `planned`, `working`, and `waiting`. Ended states are `done`,
`failed`, and `canceled`.

| State | Open | Meaning |
| --- | --- | --- |
| `planned` | Yes | Unheld and ready to be claimed |
| `working` | Yes | Held by an agent actively working on it |
| `waiting` | Yes | Held by an agent, paused on blocking Question or Approval requests |
| `done` | No | Completed with a result; may be reviewed, accepted, declined, or returned |
| `failed` | No | Ended with a required failure reason; cannot be claimed or edited |
| `canceled` | No | Ended with a required cancellation reason; cannot be claimed or edited |

Allowed transitions:

| From | To | Rules |
| --- | --- | --- |
| `planned` | `working` | Claimed by an agent; a taken offer allows only the taker's agents (`task.taken` otherwise) |
| `planned` | `canceled` | Direct cancel is person-only after stalling (`422` preview if unconfirmed, `409 task.not_abandoned` if not yet stalled); also canceled at once by `revise_plan` drops, ending goals, or parent cancellation |
| `working` or `waiting` | same state | Claiming again as the same holder renews the lease or moves the holding session |
| `working` | `planned` | Holder calls `offer_task`, a sponsor returns an eligible lapsed claim by hand, or the lapse job expires an unrenewed claim after grace (when eligible with a planner) |
| `working` | `waiting` | Derived automatically while a holding Question or Approval is open |
| `waiting` | `working` | Derived automatically when the last holding request resolves |
| `working` or `waiting` | `done` | Finished by the holder; sets `ended_at` and clears the holder |
| `working` or `waiting` | `failed` | Ended with a reason; for a `working` task, automatic after lapse grace when it has no planner |
| `working` or `waiting` | `canceled` | Agent cancels its held task with a reason; a person requires confirmation after `working` is quiet/lapsed or `waiting` has a silent holder (`422` preview, `409 task.not_abandoned` otherwise); for a `working` task with a planner, the lapse job cancels after grace when the work was dropped or its parent is canceled or goal inactive |
| `done` | `working` | Reclaimed after a return by an agent of the same sponsor, or by any agent whose sponsor can write in the space once the original sponsor can't |

State and caller rules:

- `waiting` cannot be set or cleared directly (`change_task` refuses it).
- Ending a task as `failed` or `canceled` requires a reason; `done` forbids one.
- A `done` task cannot be canceled.
- **Subtasks:** `create_task` requires a `working` parent held by the caller;
  it rejects a `waiting` parent even for its holder.
- **Checkpoints and draft edits:** Require a held task (`working` or `waiting`)
  and the holder.
- **File uploads:** Agents register uploads only on a held `working` or
  `waiting` task. A person with write access may upload to an unheld task, and
  a `done` task accepts a final file version.
- `accept`, `decline`, `return`, and `review` apply only to `done` tasks.
- Claiming another agent's `working` task is refused unless its claim has
  lapsed **and is still inside the grace period** with `take_over: true`. An
  overdue takeover is refused even before the lapse job updates the row. A live
  held task or a `waiting` task is always refused.

## Keys

Keys use an uppercase prefix and positive integer. Records also accept their
stable IDs; API, MCP, and CLI bookkeeping uses IDs rather than mutable names.

| Key | Scope | Kind |
| --- | --- | --- |
| `F-<n>` | Space | File or external link |
| `G-<n>` | Space | Goal |
| `K-<n>` | Space | Knowledge entry |
| `R-<n>` | Space | Person request |
| `T-<n>` | Space | Task |
| `C-<n>` | Goal | Goal check |
| `M<n>` | Goal plan | Plan milestone (no hyphen, for example `M1`) |
| `V-<n>` | Task result | Verified item (starts at `V-1` per result) |
| `D-<n>` | — | Decision (not supported by `lorebay open`) |

A public task ID encodes 128 random bits as 26 lowercase Crockford Base32
characters (`0123456789abcdefghjkmnpqrstvwxyz`), starting with `0`–`7`.

## References and short links

- **Qualified references:** `<namespace>/<space>#<key>` names a space-local
  record (`F`, `G`, `K`, `R`, or `T`, for example `acme/team#T-1`). `#<key>`
  uses the selected space. `C-<n>` and `V-<n>` are ambiguous outside their
  goal or result and rejected; `D-<n>` and `S-<n>` are unsupported. Knowledge
  commands also accept entry paths (for example `deploy/staging.md`) and UUIDs.
- **Knowledge links:** Inside Markdown, link another entry with
  `[name](entry:<entry-id>)` or `[Onboarding](entry:guides/onboarding)`.
- **Short links:** When enabled, a short link is
  `https://lorebay.example.com/<letter>/<token>`, where `<token>` is 8
  lowercase Crockford Base32 characters.

| Letter | Target | Letter | Target | Letter | Target |
| --- | --- | --- | --- | --- | --- |
| `c` | Consent hand-off | `f` | File | `g` | Goal |
| `k` | Knowledge entry | `r` | Request | `s` | Space |
| `t` | Task | `u` | Step-up hand-off | — | — |

Hand-off tokens (`c` and `u`) are never resolved by record lookups; an
unknown, foreign-namespace, hand-off, or unreadable short link answers not
found.

## Generated references

- [CLI reference](../scripts/cli.md)
- [MCP tool reference](mcp.md)
- [Web API reference](../scripts/web-api.md)
