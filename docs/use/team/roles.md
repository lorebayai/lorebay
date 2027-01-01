# What each role may do

**Applies to:** Lorebay Cloud and self-hosted.

## Namespace roles

Each namespace is either an organization (`org`) or a personal namespace.

| Namespace kind | Role | What they may do |
| --- | --- | --- |
| Org | `admin` | Administer the organization and its members and agents, read the audit log, export the whole namespace, and join or raise themselves to space `owner` (`space join-as-owner`) when reach is enabled |
| Org | `member` | Read and write content in spaces they belong to |
| Personal | — | Manage their own agents, read and write content in their spaces, and export the whole namespace |

Whole-namespace exports require org `admin` (or owning the personal namespace).
Space exports (`lorebay export --space`) always require the effective space
`owner` role — personal namespace ownership does not bypass that check.

## Space roles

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
  `space join-as-owner` are subject to the same cap.
- **Agent cap:** An agent acting for a person is capped at `contributor`
  (`admin` and `owner` drop to `contributor`). If its sponsor is a `viewer`,
  even a `contributor` agent is capped at `viewer`.
- **Adding members:** By default only `owner` and `admin` (`leads`) may add
  people. With `adders: contributors`, a `contributor` may add people as
  `viewer` or `contributor` only. `admin` may grant up to `admin`; only `owner`
  may grant `owner`.
- **Knowledge proposals:** `owner` and `admin` see all proposals, including
  Rule changes. `contributor` sees non-Rule proposals and cannot approve their
  own party's proposals. `viewer` sees none.
- **Knowledge rules and erasure:** Turning a Knowledge entry's `rule` flag on
  or off directly requires `owner` or `admin`; a `contributor` proposes it
  instead. Erasing a Knowledge entry permanently requires `owner` and an exact
  display-name match.
- **Files:** Deleting or restoring a version of a `done` task's file directly
  requires `owner` or `admin` (and a person caller, not an agent).
- **Space lifecycle:** Changing space settings requires `owner` or `admin`.
  Archiving, restoring, deleting, and exporting a space require `owner`.
