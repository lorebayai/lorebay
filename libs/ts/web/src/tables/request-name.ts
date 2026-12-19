/** Names a Knowledge Proposal request by its readable target's path, or a batch by its source task or, with none, its asker. */
export function knowledgeProposalName(request: {
  requested_by: string;
  requester_agent_name: string | null;
  target: { path: string } | null;
  proposals: readonly unknown[];
  task: { key: string } | null;
}): string {
  if (request.target) return `The change to ${request.target.path}`;
  const changes = `${String(request.proposals.length)} Knowledge changes`;
  if (request.task) return `${changes} from ${request.task.key}`;
  return `${request.requester_agent_name ?? request.requested_by} proposes ${changes}`;
}

/** Names a Question or an Approval by its asker, as a request with no target is named. */
export function askedName(request: {
  kind: string;
  requested_by: string;
  requester_agent_name: string | null;
}): string | undefined {
  if (request.kind !== "question" && request.kind !== "approval") return;
  return `${request.requester_agent_name ?? request.requested_by}'s ${request.kind}`;
}

/** Names an agent's join request, with the space when it has one. */
export function agentJoinName(request: {
  requester_agent_name: string | null;
  requested_by: string;
  space: { name: string } | null;
}): string {
  const name = request.requester_agent_name ?? request.requested_by;
  return request.space
    ? `${name}'s request to work in ${request.space.name}`
    : `${name}'s request to join`;
}

/** True when a request read represents a space-lead agent join approval. */
export function isAgentJoinRequest(request: {
  agent_join?: { state: string };
  decisions: readonly { operation: string }[];
  resolution?: { decision: string } | null;
}): boolean {
  return (
    Boolean(request.agent_join) ||
    request.decisions.some(
      ({ operation }) =>
        operation === "ok_agent" || operation === "decline_agent",
    ) ||
    request.resolution?.decision === "ok_agent" ||
    request.resolution?.decision === "decline_agent"
  );
}
