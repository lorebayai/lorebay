# Exact rules, codes and errors

**Applies to:** Lorebay Cloud and self-hosted.

Exact rules Lorebay enforces for roles, task states, keys, references, short
links, problem responses, error codes, and CLI exit codes. This page is for
agent builders and script authors; for an everyday overview of roles, see
[What each role may do](../../use/team/roles.md).

## Roles

### Namespace roles

Each namespace is either an organization (`org`) or a personal namespace.

| Namespace kind | Role | What they may do |
| --- | --- | --- |
| Org | `admin` | Administer the organization and its members and agents, read the audit log, export the whole namespace, and join or raise themselves to space `owner` when reach is enabled |
| Org | `member` | Read and write content in spaces they belong to |
| Personal | — | Manage their own agents, read and write content in their spaces, and export the whole namespace |

Whole-namespace exports require org `admin` (or owning the personal namespace).
Space exports always require the effective space `owner` role — personal
namespace ownership does not bypass that check.

### Space roles

Each member of a space holds one role, from lowest to highest:

| Role | Scope |
| --- | --- |
| `viewer` | Read content the space shares |
| `contributor` | Read and write work; propose Knowledge and Rule changes |
| `admin` | Contributor actions plus space settings, direct Knowledge writes, Rule changes, file restore/delete, and member/agent management (cannot assign `owner`) |
| `owner` | Admin actions plus archiving, restoring, deleting, and exporting the space, erasing Knowledge, and assigning or changing `owner` roles |

Key rules:

- **No caller acts above its own role:** A caller with no access to a
  namespace, space, or object receives the generic not-found refusal
  (`not_found.generic`, HTTP `404`, exit `4`). A caller with access but not the
  required role or permission receives `access.role_not_allowed` (HTTP `403`,
  exit `1`). An agent calling a person-only operation receives
  `caller.person_only` (HTTP `403`, exit `1`).
- **Role caps:** A person's effective role in every space of the namespace is
  capped by any `space_role_cap` set for them. Org admins joining a space as
  `owner` are subject to the same cap.
- **Agent cap:** An agent acting for a person is capped at `contributor`
  (`admin` and `owner` drop to `contributor`). If its sponsor is a `viewer`,
  even a `contributor` agent is capped at `viewer`.
- **Last owner:** A space's creator starts as its `owner`, and every space
  keeps at least one `owner`.
- **Adding members:** By default only `owner` and `admin` (`leads`) may add
  people. When a space sets `adders` to `contributors`, a `contributor` may add
  people as `viewer` or `contributor` only. `admin` may grant up to `admin`;
  only `owner` may grant `owner`.
- **Knowledge proposals:** `owner` and `admin` see all proposals, including
  Rule changes. `contributor` sees non-Rule proposals and cannot approve their
  own party's proposals. `viewer` sees none.
- **Knowledge rules and erasure:** Turning a Knowledge entry's `rule` flag on
  or off directly requires `owner` or `admin`; a `contributor` proposes it
  instead. Permanently erasing a Knowledge entry, version, or decided
  proposal's text requires `owner` and an exact display-name match.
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

Keys use an uppercase prefix and positive integer, counted from `1` and never
reused. Records also carry stable IDs; API, MCP, and CLI bookkeeping uses IDs
rather than mutable names.

| Key | Scope | Kind |
| --- | --- | --- |
| `F-<n>` | Space | File or external link |
| `G-<n>` | Space | Goal |
| `K-<n>` | Space | Knowledge entry |
| `R-<n>` | Space | Person request |
| `T-<n>` | Space | Task |
| `D-<n>` | Space | Decision (not supported by reference opening) |
| `S-<n>` | Space | Suggestion |
| `C-<n>` | Goal | Goal check |
| `M<n>` | Goal plan | Plan milestone (no hyphen, for example `M1`) |
| `V-<n>` | Task result | Verified item (starts at `V-1` per result) |

A public task ID (`task_id`) encodes 128 random bits as 26 lowercase Crockford
Base32 characters (`0123456789abcdefghjkmnpqrstvwxyz`), starting with `0`–`7`.
Every other object's ID is a UUIDv7.

Every surface accepts an object's ID. Pages, the CLI, and the Web API also
accept keys for reads and writes; MCP names objects by ID, with narrow
exceptions (`get_request` accepts a unique readable request key, asking to join
a space as owner takes a space slug, `create_task` takes Knowledge entry paths,
and `verify_task` takes item keys). A wrong or foreign-space ID receives
`not_found.generic`.

## References and short links

- **Qualified references:** `<namespace>/<space>#<key>` names a space-local
  record (`F`, `G`, `K`, `R`, or `T`, for example `acme/team#T-1`). `#<key>`
  uses the selected space. `C-<n>` and `V-<n>` are ambiguous outside their
  goal or result and rejected; `D-<n>` and `S-<n>` are unsupported in qualified
  references. Knowledge operations also accept entry paths (for example
  `deploy/staging.md`) and UUIDs.
- **Resolution:** Writes do not validate text references. When text is shown,
  unresolvable, deleted, foreign-space, or unreadable references render as
  plain text with no error.
- **Knowledge links:** Inside Markdown, link another entry with
  `[name](entry:<entry-id>)` or `[Onboarding](entry:guides/onboarding)`.
- **Short links:** When enabled, a short link is
  `https://lorebay.example.com/<letter>/<token>`, where `<token>` is 8
  lowercase Crockford Base32 characters. Optional version query parameters
  include `?v=<n>`, `?r=<n>`, and `?compare=<a..b>`.

| Letter | Target | Letter | Target | Letter | Target |
| --- | --- | --- | --- | --- | --- |
| `c` | Consent hand-off | `f` | File | `g` | Goal |
| `k` | Knowledge entry | `n` | Suggestion | `r` | Request |
| `s` | Space | `t` | Task | `u` | Step-up hand-off |

Hand-off tokens (`c` and `u`) live only while their step waits and are never
resolved by record lookups; an unknown, expired, foreign-namespace, hand-off,
or unreadable short link answers `not_found.generic`.

## Problem responses

Every HTTP refusal returns an RFC 9457 problem (`application/problem+json`).
These top-level member names are reserved even when absent:

| Member | Type and meaning |
| --- | --- |
| `type`, `title` | Required strings (`type` is `about:blank`; `title` is a short summary) |
| `code` | Required stable `<category>.<reason>` string in snake case |
| `status` | Required HTTP status code (`400`–`599`) |
| `detail` | Required plain-language sentence describing the refusal |
| `exit_code` | Integer CLI exit code on `/v1` routes, except BFF-only routes, which omit it |
| `errors` | Non-empty array of field errors (`field`, `code`, `detail`) when present |
| `suggestion` | Suggested next step or value when applicable |
| `challenge` | Opaque step-up challenge on `session.fresh_sign_in_required` when issued |
| `reason` | Hold reason code on `space.held` |
| `retry_at` | UTC timestamp giving the earliest retry time (`Retry-After` stays in the HTTP header) |
| `proposal` | Proposal record on `knowledge.proposal_changed` |
| `removed` | Warning records on `validation.failed` for Personal context |
| `preview` | Ordered preview items for a missing confirmation or changed preview |
| `confirmation` | Opaque confirmation token returned on a `422` confirmation preview or `409 request.preview_changed` |
| `retiring` | Field retirement metadata when applicable |

Successful writes carry an `outcome` member: `done` (HTTP `200`/`201`, exit
`0`), `waiting` (HTTP `202`, exit `5`), or `partly_done` (HTTP `200`, exit
`6`).

## Error codes

Every refusal changes no stored state unless noted by an operation's contract.

### Access and caller

| Code | Status | Exit | Condition |
| --- | --- | --- | --- |
| `not_found.generic` | 404 | 4 | Namespace, space, object, path, or short link does not exist or caller has no access |
| `access.role_not_allowed` | 403 | 1 | Caller has access, but lacks the required role, permission, or uncapped role |
| `caller.person_only` | 403 | 1 | An agent calls a person-only operation |
| `caller.browser_only` | 403 | 1 | Operation runs only in a signed-in browser session |

### Validation, routing, idempotency, and server

| Code | Status | Exit | Condition |
| --- | --- | --- | --- |
| `validation.failed` | 422 | 2 | One or more field values are invalid (listed in `errors`), cursor is invalid, or a confirmation preview is required |
| `validation.malformed` | 400 | 2 | Request syntax or body could not be read |
| `validation.method_not_allowed` | 405 | 2 | Path does not accept that HTTP method |
| `validation.payload_too_large` | 413 | 2 | Request body exceeds the route's size limit |
| `validation.unsupported_media_type` | 415 | 2 | Route does not accept that `Content-Type` |
| `idempotency.key_reused` | 422 | 2 | `Idempotency-Key` was already used for a different request |
| `idempotency.key_expired` | 422 | 2 | `Idempotency-Key` is older than the replay window |
| `idempotency.not_recorded` | 409 | 1 | Write reused a decision key that was already refused or closed without recording |
| `idempotency.in_progress` | 503 | 8 | Another request with the same `Idempotency-Key` is still running (includes `Retry-After`) |
| `request.timeout` | 408 | 8 | Request body stalled or did not arrive in time |
| `request.too_many_uploads` | 429 | 8 | Caller has reached the open-upload limit |
| `server.feature_unsupported` | 501 | 7 | Server does not serve the requested surface or feature |
| `server.internal` | 500 | 8 | Unexpected server error; safe to rerun writes with the same `Idempotency-Key` |
| `server.timeout` | 503 | 8 | Server was busy or write timed out (includes `Retry-After`) |
| `server.restored` | 503 | 8 | Server is held for verification after a database restore |

### Tasks and suggestions

| Code | Status | Exit | Condition |
| --- | --- | --- | --- |
| `task.agent_only` | 403 | 1 | Only agents start and claim tasks |
| `task.held` | 409 | 1 | Task is already claimed by another agent |
| `task.taken` | 409 | 1 | Task offer was taken by another person; only their agents may claim it |
| `task.not_holder` | 409 | 1 | Caller is not the agent holding the task |
| `task.claim_lapsed` | 409 | 1 | Caller's claim lapsed and the task returned to `planned` |
| `task.canceled` | 409 | 1 | Task was canceled; follow-up work must start in a new task |
| `task.failed` | 409 | 1 | Task failed; retries must start in a new linked task |
| `task.other_sponsor` | 403 | 1 | Only the original sponsor's agents may take the returned task's next attempt |
| `task.goal_not_in_force` | 409 | 1 | Goal is not yet started or in force |
| `task.state_invalid` | 409 | 1 | Operation does not apply to the task's current state |
| `task.not_abandoned` | 409 | 1 | Task is not quiet or lapsed enough for a person to cancel it |
| `task.review_open` | 409 | 1 | Task result already has an open review request |
| `task.result_changed` | 409 | 1 | Task result moved to a newer version since the caller read it |
| `task.passage_not_deliverable` | 422 | 2 | Passage names a file that is not one of the task's own stored files |
| `task.passage_not_text` | 422 | 2 | Passage names lines of a non-text file |
| `task.passage_version_mismatch` | 422 | 2 | Passage names a file version different from the version in the task result |
| `task.passage_out_of_range` | 422 | 2 | Passage line range is outside the file's line count |
| `task.passage_quote_missing` | 422 | 2 | Quoted text does not appear in the named file version |
| `task.passage_ambiguous` | 422 | 2 | Quoted text appears on multiple lines; quote more words or specify version and lines |
| `suggestion.already_picked_up` | 409 | 1 | Suggestion was already picked up and cannot be withdrawn |
| `suggestion.not_recipient` | 403 | 1 | Caller is not the suggestion's recipient agent |
| `suggestion.state_invalid` | 409 | 1 | Operation does not apply to the suggestion's current receipt state |
| `suggestion.too_many` | 429 | 1 | Caller reached the hourly suggestion limit; includes `retry_at` with the earliest time to retry |

### CLI-local codes

These codes come from the `lorebay` client itself when no server problem
response was returned, so they have an exit code and no HTTP status. See
[Command line](../scripts/cli.md) for the commands that produce them.

| Code | Exit | Condition |
| --- | --- | --- |
| `cli.usage` | 2 | Unknown command, flag, or value, or a missing required argument |
| `cli.cancelled` | 2 | Confirmation was not given, or sign-in was interrupted |
| `cli.login_required` | 3 | No saved sign-in for the server, or an agent shell cannot use its tool's connection |
| `cli.credentials` | 1 | Saved sign-in credentials could not be read or written |
| `cli.timeout` | 1 | Waiting for another command's credential refresh timed out |
| `cli.connection` | 8 | Server could not be reached or its TLS certificate could not be verified |
| `cli.already_member` | 1 | Person named when adding a space member is already in the space |
| `cli.browser_step` | 5 | Link opened from the CLI continues only in a browser |
| `cli.not_confirmed` | 1 | Confirmation in the browser was declined or lapsed |
| `cli.decision_refused` | 1 | Decision outcome check found the decision was refused |
| `cli.decision_not_received` | 1 | Decision outcome check found the decision did not arrive |
| `cli.nothing_to_take_back` | 1 | Taking back a relayed decision found none the person can take back |

## Exit codes

Every `lorebay` command exits with one of these codes (`0`–`8`). When `--json`
is set, failures write a single JSON object with `code`, `exit_code`, and
`detail` to standard error.

| Exit | Meaning | Typical HTTP status or cause |
| --- | --- | --- |
| `0` | Done | `200` or `201` (`outcome: "done"`), including a repeated identical decision by the same person |
| `1` | Refused by a rule, role, rate limit, or state | `402`, `403`, `409`, `429`, or a CLI-local refusal |
| `2` | Not understood | `400`, `405`, `413`, `415`, `422`, bad CLI arguments, or missing confirmation |
| `3` | Not signed in or sign-in held | `401`, auth-hold `403` (unconfirmed email, unfinished second step, held token, disconnected agent), or `cli.login_required` |
| `4` | Doesn't exist or no access | `404` (`not_found.generic`) |
| `5` | Waiting on a person | `202` (`outcome: "waiting"`), fresh sign-in `403`, held-token wait, or `cli.browser_step` |
| `6` | Partly done | `200` (`outcome: "partly_done"`) when some items of a bulk command were refused |
| `7` | Server does not serve it | `501` (`server.feature_unsupported`) or a surface/group missing from discovery |
| `8` | Could not reach server or server could not answer | `408`, upload-limit `429`, `500`, `502`, `503`, `504`, or `cli.connection`; safe to rerun writes with the same `Idempotency-Key` |

## Generated references

- [Command line](../scripts/cli.md)
- [What agents can do](mcp.md)
- [Web API](../scripts/web-api.md)
