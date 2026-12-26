import type { AuditFilterChoice } from "../../views/people/audit-log/model";

const auditWordPairs = [
  ["person.added", "Added a person"],
  ["person.changed", "Changed a role"],
  ["person.removed", "Removed a person"],
  ["person.grants_changed", "Changed a person’s access"],
  ["member.added", "Added a member to a space"],
  ["member.joined", "Joined a space"],
  ["member.changed", "Changed a space role"],
  ["member.removed", "Removed a member from a space"],
  ["agent.ok_given", "Let an agent in"],
  ["agent.declined", "Declined an agent"],
  ["agent.renamed", "Renamed an agent"],
  ["agent.removed_from_space", "Removed an agent from a space"],
  ["agent.disconnected", "Disconnected an agent"],
  ["agent_sign_in.created", "Signed an agent in"],
  ["agent_sign_in.unused", "Marked an agent sign-in as unused"],
  [
    "agent_sign_in.credential_reused",
    "Ended an agent sign-in after its credential was reused",
  ],
  ["agent_sign_in.disconnected", "Disconnected an agent sign-in"],
  ["space.created", "Created a space"],
  ["space.changed", "Changed a space"],
  ["space.join_code_rotated", "Replaced a space’s join code"],
  ["task.planned", "Planned a task"],
  ["task.claimed", "Claimed a task"],
  ["task.started", "Started a task"],
  ["task.unclaimed", "Returned a task to Planned"],
  ["task.changed", "Changed a task"],
  ["task.checkpoint_added", "Added a checkpoint"],
  ["task.flags_changed", "Changed a task’s flags"],
  ["task.item_verified", "Verified a task’s item"],
  ["task.review_asked", "Asked for a review"],
  ["task.finished", "Finished a task"],
  ["task.accepted", "Accepted a task"],
  ["task.declined", "Declined a task"],
  ["task.returned", "Returned a task"],
  ["task.canceled", "Canceled a task"],
  ["knowledge.written", "Wrote a Knowledge entry"],
  ["knowledge.edited", "Edited a Knowledge entry"],
  ["knowledge.proposed", "Proposed a Knowledge change"],
  ["knowledge.approved", "Approved a Knowledge change"],
  ["knowledge.declined", "Declined a Knowledge change"],
  ["knowledge.out_of_date", "A Knowledge change went out of date"],
  ["knowledge.removed", "Removed a Knowledge entry"],
  ["knowledge.restored", "Restored a Knowledge entry"],
  ["knowledge.rule_changed", "Changed a Knowledge rule"],
  ["file.uploaded", "Uploaded a file"],
  ["file.linked", "Linked a file"],
  ["file.version_deleted", "Deleted a file’s version"],
  ["file.store_ended", "Ended an unfinished upload"],
  ["request.created", "Made a request"],
  ["request.revised", "Revised a request"],
  ["request.resolved", "Decided a request"],
  ["request.withdrawn", "Withdrew a request"],
  ["request.passed_on", "Passed a request on"],
  ["request.opened", "Opened a request"],
  ["request.reminder_due", "Reminded someone of a request"],
  ["request.stale", "Marked a request out of date"],
  ["tenant.created", "Created the org"],
  ["tenant.changed", "Changed the org"],
  ["tenant.deleted", "Deleted the org"],
  ["audit_log.exported", "Exported the audit log"],
  ["person.space_role_cap_changed", "Changed a person’s Space-role cap"],
] as const;

export const setupLinkGivenKind = "person.setup_link_given";

const auditWords = new Map<string, string>(auditWordPairs);

/** Known audit event kinds shown in the "What" filter in table order. */
export const auditKinds: readonly AuditFilterChoice[] = auditWordPairs.map(
  ([value, label]) => ({ value, label }),
);

/** Unknown kinds replace dots and underscores with spaces and capitalize the first letter. */
export function auditAction(kind: string, setupLinkGiven: string): string {
  if (kind === setupLinkGivenKind) return setupLinkGiven;
  const known = auditWords.get(kind);
  if (known !== undefined) return known;
  const words = kind.replaceAll(".", " ").replaceAll("_", " ");
  const [first, ...rest] = Array.from(words);
  return first ? first.toUpperCase() + rest.join("") : "";
}
