import type { Translate } from "@lorebay/ui/messages";
import type { AuditFilterChoice } from "../../views/people/audit-log/model";

const eventKeys = new Map<string, Parameters<Translate>[0]>([
  ["person.added", "web.audit.event.personAdded"],
  ["person.changed", "web.audit.event.personChanged"],
  ["person.removed", "web.audit.event.personRemoved"],
  ["person.grants_changed", "web.audit.event.personGrantsChanged"],
  ["member.added", "web.audit.event.memberAdded"],
  ["member.joined", "web.audit.event.memberJoined"],
  ["member.changed", "web.audit.event.memberChanged"],
  ["member.removed", "web.audit.event.memberRemoved"],
  ["agent.ok_given", "web.audit.event.agentOkGiven"],
  ["agent.declined", "web.audit.event.agentDeclined"],
  ["agent.renamed", "web.audit.event.agentRenamed"],
  ["agent.removed_from_space", "web.audit.event.agentRemovedFromSpace"],
  ["agent.disconnected", "web.audit.event.agentDisconnected"],
  ["agent_sign_in.created", "web.audit.event.agentSignInCreated"],
  ["agent_sign_in.unused", "web.audit.event.agentSignInUnused"],
  [
    "agent_sign_in.credential_reused",
    "web.audit.event.agentSignInCredentialReused",
  ],
  ["agent_sign_in.disconnected", "web.audit.event.agentSignInDisconnected"],
  ["space.created", "web.audit.event.spaceCreated"],
  ["space.changed", "web.audit.event.spaceChanged"],
  ["space.join_code_rotated", "web.audit.event.spaceJoinCodeRotated"],
  ["task.planned", "web.audit.event.taskPlanned"],
  ["task.claimed", "web.audit.event.taskClaimed"],
  ["task.started", "web.audit.event.taskStarted"],
  ["task.unclaimed", "web.audit.event.taskUnclaimed"],
  ["task.changed", "web.audit.event.taskChanged"],
  ["task.checkpoint_added", "web.audit.event.taskCheckpointAdded"],
  ["task.flags_changed", "web.audit.event.taskFlagsChanged"],
  ["task.item_verified", "web.audit.event.taskItemVerified"],
  ["task.review_asked", "web.audit.event.taskReviewAsked"],
  ["task.finished", "web.audit.event.taskFinished"],
  ["task.accepted", "web.audit.event.taskAccepted"],
  ["task.declined", "web.audit.event.taskDeclined"],
  ["task.returned", "web.audit.event.taskReturned"],
  ["task.canceled", "web.audit.event.taskCanceled"],
  ["knowledge.written", "web.audit.event.knowledgeWritten"],
  ["knowledge.edited", "web.audit.event.knowledgeEdited"],
  ["knowledge.proposed", "web.audit.event.knowledgeProposed"],
  ["knowledge.approved", "web.audit.event.knowledgeApproved"],
  ["knowledge.declined", "web.audit.event.knowledgeDeclined"],
  ["knowledge.out_of_date", "web.audit.event.knowledgeOutOfDate"],
  ["knowledge.removed", "web.audit.event.knowledgeRemoved"],
  ["knowledge.restored", "web.audit.event.knowledgeRestored"],
  ["knowledge.rule_changed", "web.audit.event.knowledgeRuleChanged"],
  ["file.uploaded", "web.audit.event.fileUploaded"],
  ["file.linked", "web.audit.event.fileLinked"],
  ["file.version_deleted", "web.audit.event.fileVersionDeleted"],
  ["file.store_ended", "web.audit.event.fileStoreEnded"],
  ["request.created", "web.audit.event.requestCreated"],
  ["request.revised", "web.audit.event.requestRevised"],
  ["request.resolved", "web.audit.event.requestResolved"],
  ["request.withdrawn", "web.audit.event.requestWithdrawn"],
  ["request.passed_on", "web.audit.event.requestPassedOn"],
  ["request.opened", "web.audit.event.requestOpened"],
  ["request.reminder_due", "web.audit.event.requestReminderDue"],
  ["request.stale", "web.audit.event.requestStale"],
  ["tenant.created", "web.audit.event.tenantCreated"],
  ["tenant.changed", "web.audit.event.tenantChanged"],
  ["tenant.deleted", "web.audit.event.tenantDeleted"],
  ["audit_log.exported", "web.audit.event.auditLogExported"],
  [
    "person.space_role_cap_changed",
    "web.audit.event.personSpaceRoleCapChanged",
  ],
]);

/** Known audit event kinds shown in the "What" filter in table order. */
export function auditKinds(t: Translate): AuditFilterChoice[] {
  return Array.from(eventKeys, ([value, key]) => ({ value, label: t(key) }));
}

/** Unknown kinds replace dots and underscores with spaces and capitalize the first letter. */
export function auditAction(t: Translate, kind: string): string {
  const key = eventKeys.get(kind);
  if (key !== undefined) return t(key);
  const words = kind.replaceAll(".", " ").replaceAll("_", " ");
  const [first, ...rest] = Array.from(words);
  return first ? first.toUpperCase() + rest.join("") : "";
}
